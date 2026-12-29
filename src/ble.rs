//! Finds a Spark amp, connects to it, and exchanges messages with it.

use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex};
use embassy_sync::channel::{Receiver, Sender};
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer, with_timeout};
use spark_protocol::{Command, Encoder, Message};
use trouble_host::prelude::*;

use crate::radio::BleController;
use crate::ui::Status;

const SERVICE: u16 = 0xFFC0;
const WRITE_CHARACTERISTIC: u16 = 0xFFC1;
const NOTIFY_CHARACTERISTIC: u16 = 0xFFC2;

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 2; // Signalling and ATT
const SERVICES_MAX: usize = 1;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_DELAY: Duration = Duration::from_secs(1);

type BleError = BleHostError<<BleController as embedded_io::ErrorType>::Error>;
type BleStack<'a> = Stack<'a, BleController, DefaultPacketPool>;
type CommandReceiver = Receiver<'static, CriticalSectionRawMutex, Command, 4>;
type StatusSender = Sender<'static, CriticalSectionRawMutex, Status, 4>;

pub async fn run(controller: BleController, commands: CommandReceiver, status: StatusSender) -> ! {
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
            if let Err(error) = session(&stack, &mut central, &finder, commands, status).await {
                warn!("Session ended: {:?}", error);
            }
            status.send(Status::Disconnected).await;
            Timer::after(RETRY_DELAY).await;
        }
    };
    match select(host, app).await {
        Either::First(result) => defmt::panic!("BLE host stopped: {:?}", result),
        Either::Second(never) => never,
    }
}

/// Finds an amp and talks to it until the connection is lost.
async fn session(
    stack: &BleStack<'_>,
    central: &mut Central<'_, BleController, DefaultPacketPool>,
    finder: &AmpFinder,
    commands: CommandReceiver,
    status: StatusSender,
) -> Result<(), BleError> {
    status.send(Status::Scanning).await;
    let amp = finder.find(central).await?;
    info!("Found an amp at {:?}", amp);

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
    let client = GattClient::<_, DefaultPacketPool, SERVICES_MAX>::new(stack, &connection).await?;

    // The client's task has to run for any of its other methods to finish.
    match select(client.task(), talk(&client, commands, status)).await {
        Either::First(result) | Either::Second(result) => result,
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
    let mut notifications = client.subscribe(&notify, false).await?;

    info!("Connected");
    status.send(Status::Connected).await;

    let receive = async {
        loop {
            let data = notifications.next().await;
            match spark_protocol::decode(data.as_ref()) {
                Some(Message::AmpName(name)) => {
                    info!("The amp is called {}", name.as_str());
                    status.send(Status::AmpName(name)).await;
                }
                None => info!("Unknown message: {=[u8]:02X}", data.as_ref()),
            }
        }
    };
    let send = async {
        let mut encoder = Encoder::default();
        let block = encoder.encode(Command::GetAmpName);
        client.write_characteristic(&write, &block).await?;

        // These were queued before we were connected.
        commands.clear();
        loop {
            let command = commands.receive().await;
            let block = encoder.encode(command);
            client.write_characteristic(&write, &block).await?;
            if let Command::SetHardwarePreset(preset) = command {
                info!("Switched to preset {}", preset);
                status.send(Status::Preset(preset)).await;
            }
        }
    };
    match select(receive, send).await {
        Either::First(never) => never,
        Either::Second(result) => result,
    }
}

/// Watches advertisements for a device with the Spark's service.
#[derive(Default)]
struct AmpFinder {
    found: Signal<NoopRawMutex, Address>,
}

impl AmpFinder {
    async fn find(
        &self,
        central: &mut Central<'_, BleController, DefaultPacketPool>,
    ) -> Result<Address, BleError> {
        self.found.reset();
        let mut scanner = Scanner::new(central);
        let scan = scanner.scan(&ScanConfig::default()).await?;
        let address = self.found.wait().await;
        scan.stop().await;
        Ok(address)
    }
}

impl EventHandler for AmpFinder {
    fn on_adv_reports(&self, reports: LeAdvReportsIter<'_>) {
        for report in reports.flatten() {
            if advertises_service(report.data) {
                self.found.signal(Address {
                    kind: report.addr_kind,
                    addr: report.addr,
                });
            }
        }
    }
}

fn advertises_service(data: &[u8]) -> bool {
    AdStructure::decode(data).flatten().any(|ad| match ad {
        AdStructure::CompleteServiceUuids16(uuids)
        | AdStructure::IncompleteServiceUuids16(uuids) => uuids.contains(&SERVICE.to_le_bytes()),
        _ => false,
    })
}
