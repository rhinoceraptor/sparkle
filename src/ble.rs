//! Finds Spark amps, connects to the selected one, and exchanges messages with
//! it.

use core::cell::RefCell;

use amp_list::{AmpList, Report};
use defmt::{info, warn};
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_sync::blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex};
use embassy_sync::channel::{Receiver, Sender};
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use spark_protocol::{Command, Encoder, Message};
use trouble_host::prelude::*;

use crate::radio::BleController;
use crate::ui::Status;

const SERVICE: u16 = 0xFFC0;
const WRITE_CHARACTERISTIC: u16 = 0xFFC1;
const NOTIFY_CHARACTERISTIC: u16 = 0xFFC2;

/// One to use, and one that may still be disconnecting.
const CONNECTIONS_MAX: usize = 2;
const L2CAP_CHANNELS_MAX: usize = 2; // Signalling and ATT
const SERVICES_MAX: usize = 1;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_DELAY: Duration = Duration::from_secs(1);
const EXPIRE_INTERVAL: Duration = Duration::from_secs(1);

type BleError = BleHostError<<BleController as embedded_io::ErrorType>::Error>;
type BleStack<'a> = Stack<'a, BleController, DefaultPacketPool>;
type CommandReceiver = Receiver<'static, CriticalSectionRawMutex, Command, 4>;
type Selection = Signal<CriticalSectionRawMutex, usize>;
type StatusSender = Sender<'static, CriticalSectionRawMutex, Status, 4>;

pub async fn run(
    controller: BleController,
    commands: CommandReceiver,
    selection: &Selection,
    status: StatusSender,
) -> ! {
    // Any address will do, as long as the top two bits are set.
    let address = Address::random([0xB4, 0xE6, 0x2D, 0xB2, 0x1B, 0xF6]);
    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> =
        HostResources::new();
    let stack = trouble_host::new(controller, &mut resources)
        .set_random_address(address)
        .build();
    let mut runner = stack.runner();
    let mut central = stack.central();
    let finder = AmpFinder::default();

    let host = runner.run_with_handler(&finder);
    let app = async {
        loop {
            if let Err(error) =
                session(&stack, &mut central, &finder, commands, selection, status).await
            {
                warn!("Session ended: {:?}", error);
                Timer::after(RETRY_DELAY).await;
            }
        }
    };
    match select3(host, app, finder.publish(status)).await {
        Either3::First(result) => defmt::panic!("BLE host stopped: {:?}", result),
        Either3::Second(never) | Either3::Third(never) => never,
    }
}

/// Connects to the selected amp, and talks to it until the connection is lost
/// or another amp is selected.
async fn session(
    stack: &BleStack<'_>,
    central: &mut Central<'_, BleController, DefaultPacketPool>,
    finder: &AmpFinder,
    commands: CommandReceiver,
    selection: &Selection,
    status: StatusSender,
) -> Result<(), BleError> {
    finder.amps.borrow_mut().set_connected(false, now());
    // Connecting isn't possible while scanning, so this scan ends first.
    let scan = Scanner::new(central).scan(&ScanConfig::default()).await?;
    let amp = finder.wait_for_selected(selection, status).await;
    finder.amps.borrow_mut().set_connected(true, now());
    scan.stop().await;

    // This can't be interrupted by selecting another amp. A connection that's
    // made just as we give up on it could be left open.
    info!("Connecting to {:?}", amp);
    status.send(Status::Connecting).await;
    let accept = [amp];
    let config = ConnectConfig {
        connect_params: RequestedConnParams {
            min_connection_interval: Duration::from_micros(7_500),
            max_connection_interval: Duration::from_millis(15),
            supervision_timeout: Duration::from_secs(4),
            ..Default::default()
        },
        scan_config: ScanConfig {
            filter_accept_list: &accept,
            ..Default::default()
        },
    };
    let connection = with_timeout(CONNECT_TIMEOUT, central.connect(&config))
        .await
        .map_err(|_| Error::Timeout)??;

    // Keeps the list of amps up to date, mostly leaving the radio to the
    // connection. We can do without it.
    let background = ScanConfig {
        interval: Duration::from_millis(500),
        window: Duration::from_millis(50),
        ..Default::default()
    };
    let _scan = Scanner::new(central)
        .scan(&background)
        .await
        .inspect_err(|error| warn!("Can't look for other amps: {:?}", error));

    info!("Connected, looking for the service");
    let talk = async {
        let client =
            GattClient::<_, DefaultPacketPool, SERVICES_MAX>::new(stack, &connection).await?;
        // The client's task has to run for any of its other methods to finish.
        match select(client.task(), talk(&client, commands, status)).await {
            Either::First(result) | Either::Second(result) => result,
        }
    };
    match select(talk, finder.wait_for_change(selection)).await {
        Either::First(result) => result,
        Either::Second(()) => Ok(()),
    }
}

async fn talk(
    client: &GattClient<'_, BleController, DefaultPacketPool, SERVICES_MAX>,
    commands: CommandReceiver,
    status: StatusSender,
) -> Result<(), BleError> {
    let services = client.services_by_uuid(&Uuid::new_short(SERVICE)).await?;
    let service = services.first().ok_or(Error::NotFound)?;
    let notify: Characteristic<[u8]> = client
        .characteristic_by_uuid(service, &Uuid::new_short(NOTIFY_CHARACTERISTIC))
        .await?;
    let write: Characteristic<[u8]> = client
        .characteristic_by_uuid(service, &Uuid::new_short(WRITE_CHARACTERISTIC))
        .await?;
    info!(
        "Characteristic properties: write {=u8:02X}, notify {=u8:02X}",
        write.props.to_raw(),
        notify.props.to_raw()
    );
    let mut notifications = client.subscribe(&notify, false).await?;

    info!("Ready");
    status.send(Status::Connected).await;

    let receive = async {
        loop {
            let data = notifications.next().await;
            match spark_protocol::decode(data.as_ref()) {
                Some(Message::AmpName(name)) => {
                    info!("The amp is called {}", name.as_str());
                    status.send(Status::AmpName(name)).await;
                }
                Some(Message::HardwarePreset(preset)) => {
                    info!("The amp is on preset {}", preset);
                    status.send(Status::Preset(preset)).await;
                }
                None => info!("Unknown message: {=[u8]:02X}", data.as_ref()),
            }
        }
    };
    let send = async {
        let mut encoder = Encoder::default();
        for command in [Command::GetAmpName, Command::GetHardwarePreset] {
            let block = encoder.encode(command);
            write_block(client, &write, &block).await?;
        }

        // These were queued before we were connected.
        commands.clear();
        loop {
            let command = commands.receive().await;
            let block = encoder.encode(command);
            write_block(client, &write, &block).await?;
            if let Command::SetHardwarePreset(preset) = command {
                info!("Switched to preset {}", preset);
                status.send(Status::Preset(Some(preset))).await;
            }
        }
    };
    match select(receive, send).await {
        Either::First(never) => never,
        Either::Second(result) => result,
    }
}

/// Writes a command, without asking for a response if the amp allows that. The
/// projects that support the Spark 40 all do it that way.
async fn write_block(
    client: &GattClient<'_, BleController, DefaultPacketPool, SERVICES_MAX>,
    write: &Characteristic<[u8]>,
    block: &[u8],
) -> Result<(), BleError> {
    if write.props.any(&[CharacteristicProp::WriteWithoutResponse]) {
        client
            .write_characteristic_without_response(write, block)
            .await
    } else {
        client.write_characteristic(write, block).await
    }
}

/// Watches advertisements for amps, which are the devices with the Spark's
/// service.
#[derive(Default)]
struct AmpFinder {
    amps: RefCell<AmpList<Address>>,
    /// The names or the selection changed.
    changed: Signal<NoopRawMutex, ()>,
    /// The selected amp was seen.
    seen: Signal<NoopRawMutex, Address>,
}

impl AmpFinder {
    /// Waits until an amp is selected and ready to connect to.
    async fn wait_for_selected(&self, selection: &Selection, status: StatusSender) -> Address {
        loop {
            // Only what's seen from now on counts.
            self.seen.reset();
            if self.amps.borrow().selected().is_some() {
                status.send(Status::Waiting).await;
            }
            match select(self.seen.wait(), self.wait_for_change(selection)).await {
                Either::First(address) => return address,
                Either::Second(()) => {}
            }
        }
    }

    /// Waits until a different amp is selected.
    async fn wait_for_change(&self, selection: &Selection) {
        loop {
            let slot = selection.wait().await;
            if self.amps.borrow_mut().select(slot) {
                self.changed.signal(());
                return;
            }
        }
    }

    /// Keeps the amps on the display up to date.
    async fn publish(&self, status: StatusSender) -> ! {
        self.changed.signal(());
        loop {
            // Checks now and then whether any have gone.
            let changed = with_timeout(EXPIRE_INTERVAL, self.changed.wait()).await;
            let expired = self.amps.borrow_mut().expire(now());
            if changed.is_ok() || expired {
                let update = {
                    let amps = self.amps.borrow();
                    Status::Amps {
                        names: amps.names(),
                        selected: amps.selected_slot(),
                    }
                };
                status.send(update).await;
            }
        }
    }
}

impl EventHandler for AmpFinder {
    fn on_adv_reports(&self, reports: LeAdvReportsIter<'_>) {
        let mut amps = self.amps.borrow_mut();
        for report in reports.flatten() {
            let address = Address {
                kind: report.addr_kind,
                addr: report.addr,
            };
            if amps.report(address, parse(report.data), now()) {
                self.changed.signal(());
            }
            if amps.selected() == Some(address) {
                self.seen.signal(address);
            }
        }
    }
}

fn parse(data: &[u8]) -> Report<'_> {
    let mut report = Report::default();
    for ad in AdStructure::decode(data).flatten() {
        match ad {
            AdStructure::CompleteServiceUuids16(uuids)
            | AdStructure::IncompleteServiceUuids16(uuids) => {
                report.is_amp |= uuids.contains(&SERVICE.to_le_bytes());
            }
            AdStructure::CompleteLocalName(name) => report.name = str::from_utf8(name).ok(),
            _ => {}
        }
    }
    report
}

/// The time since startup, in seconds.
fn now() -> u64 {
    Instant::now().as_secs()
}
