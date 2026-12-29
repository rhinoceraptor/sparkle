//! Finds Spark amps, connects to the selected one, and exchanges messages with
//! it.

use core::cell::{Cell, RefCell};
use core::future::pending;
use core::num::NonZeroU8;

use amp_list::{AmpList, Report};
use defmt::{Debug2Format, info, unwrap, warn};
use embassy_futures::select::{Either, Either3, Either4, select, select3, select4};
use embassy_sync::blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex};
use embassy_sync::channel::Sender;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use heapless::Vec;
use spark_protocol::{
    Block, Command, Decoder, Encoder, MAX_TONE_LEN, Message, UPLOAD, Upload, models,
};
use trouble_host::prelude::*;
use ui::Status;

use crate::commands::Commands;
use crate::radio::BleController;

const SERVICE: u16 = 0xFFC0;
const WRITE_CHARACTERISTIC: u16 = 0xFFC1;
const NOTIFY_CHARACTERISTIC: u16 = 0xFFC2;

/// One to use, and one that may still be disconnecting.
const CONNECTIONS_MAX: usize = 2;
const L2CAP_CHANNELS_MAX: usize = 2; // Signalling and ATT
const SERVICES_MAX: usize = 1;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_DELAY: Duration = Duration::from_secs(1);
/// A tone takes the longest, at almost a second.
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);
/// How long to wait after turning a dial, before checking what the amp made of
/// it. It doesn't reply to that, and reading a tone holds up other commands.
const SETTLE_TIME: Duration = Duration::from_secs(1);
const EXPIRE_INTERVAL: Duration = Duration::from_secs(1);

type BleError = BleHostError<<BleController as embedded_io::ErrorType>::Error>;
type BleStack<'a> = Stack<'a, BleController, DefaultPacketPool>;
type Selection = Signal<CriticalSectionRawMutex, usize>;
type StatusSender = Sender<'static, CriticalSectionRawMutex, Status, 4>;

/// What the user interface asks of the amp.
#[derive(Clone, Copy)]
pub struct Requests {
    pub commands: &'static Commands,
    /// The preset to store the settings in use as.
    pub save: &'static Signal<CriticalSectionRawMutex, NonZeroU8>,
}

pub async fn run(
    controller: BleController,
    requests: Requests,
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
                session(&stack, &mut central, &finder, requests, selection, status).await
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
    requests: Requests,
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
        match select(client.task(), talk(&client, &connection, requests, status)).await {
            Either::First(result) | Either::Second(result) => result,
        }
    };
    let events = handle_events(stack, &connection);
    // Events come first, so that the reason for a disconnection is logged before
    // the client's error ends the session.
    match select3(events, talk, finder.wait_for_change(selection)).await {
        Either3::First(never) => never,
        Either3::Second(result) => result,
        Either3::Third(()) => Ok(()),
    }
}

/// Answers the amp's requests to change the connection parameters, and logs why
/// the connection was lost. The GATT client notices the loss by itself.
async fn handle_events(stack: &BleStack<'_>, connection: &Connection<'_, DefaultPacketPool>) -> ! {
    loop {
        match connection.next().await {
            ConnectionEvent::RequestConnectionParams(request) => {
                info!("The amp asked for {:?}", request.params());
                if let Err(error) = request.accept(None, stack).await {
                    warn!("Couldn't change the connection parameters: {:?}", error);
                }
            }
            ConnectionEvent::Disconnected { reason } => info!("Disconnected: {:?}", reason),
            event => info!("Connection event: {:?}", event),
        }
    }
}

async fn talk(
    client: &GattClient<'_, BleController, DefaultPacketPool, SERVICES_MAX>,
    connection: &Connection<'_, DefaultPacketPool>,
    requests: Requests,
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
        "Characteristic properties: write {=u8:02X}, notify {=u8:02X}, MTU {}",
        write.props.to_raw(),
        notify.props.to_raw(),
        connection.att_mtu()
    );
    let mut notifications = client.subscribe(&notify, false).await?;

    info!("Ready");
    status.send(Status::Connected).await;

    let exchange = Exchange::default();
    // Another preset was selected on the amp, so there's a new tone.
    let tone_changed = Signal::<NoopRawMutex, ()>::new();

    let receive = async {
        let mut decoder = Decoder::default();
        loop {
            let data = notifications.next().await;
            for &byte in data.as_ref() {
                match decoder.push(byte) {
                    Some(Ok(message)) => {
                        let is_tone = matches!(message, Message::Tone(_));
                        if is_tone {
                            exchange.keep_tone(decoder.tone());
                        }
                        let answered = exchange.receive(&message);
                        let is_changed = matches!(
                            message,
                            Message::HardwarePreset(_) | Message::ModelReplaced { .. }
                        );
                        if answered.is_none() && is_changed {
                            tone_changed.signal(());
                        }
                        log(&message);
                        // This would move a dial back that was turned in the
                        // meantime. We'll ask again after that command.
                        let is_outdated = is_tone && !requests.commands.is_empty();
                        let is_stored =
                            matches!(answered, Some(Request::Command(Command::GetStoredTone(_))));
                        if !is_outdated && !is_stored {
                            status.send(Status::Received(message)).await;
                        }
                    }
                    Some(Err(chunk)) => info!("Unknown message: {=[u8]:02X}", chunk),
                    None => {}
                }
            }
        }
    };
    let send = async {
        let mut writer = Writer {
            client,
            connection,
            write: &write,
            encoder: Encoder::default(),
            exchange: &exchange,
        };
        for command in [
            Command::GetAmpName,
            Command::GetFirmware,
            Command::GetHardwarePreset,
        ] {
            writer.send(&command).await?;
        }
        tone_changed.signal(());

        // These were queued before we were connected.
        requests.commands.clear();
        requests.save.reset();
        // When to check the dials, if any were turned.
        let mut check_at = None;
        loop {
            let settled = async {
                match check_at {
                    Some(time) => Timer::at(time).await,
                    None => pending().await,
                }
            };
            // Commands come first, as they are to be saved too.
            let next = select4(
                requests.commands.receive(),
                requests.save.wait(),
                tone_changed.wait(),
                settled,
            );
            let command = match next.await {
                Either4::First(command) => command,
                Either4::Second(preset) => {
                    let is_saved = writer.save(preset).await?;
                    info!("Saving as preset {}: {}", preset, is_saved);
                    status.send(Status::Saved(is_saved)).await;
                    tone_changed.signal(());
                    continue;
                }
                Either4::Third(()) | Either4::Fourth(()) => Command::GetTone,
            };
            match command {
                Command::TurnDial { .. } => check_at = Some(Instant::now() + SETTLE_TIME),
                Command::GetTone => check_at = None,
                _ => {}
            }
            let is_done = writer.send(&command).await?;
            if !is_done {
                // Find out what the amp is doing instead. This also asks for
                // the tone again if that's what failed.
                writer.send(&Command::GetHardwarePreset).await?;
                tone_changed.signal(());
                continue;
            }
            status.send(Status::Done(command.clone())).await;

            // Like the app, turn on whatever was just selected.
            let selected = match command {
                Command::SetHardwarePreset(_) => {
                    tone_changed.signal(());
                    continue;
                }
                Command::ReplaceModel { to, .. } => to,
                Command::SetReverbType(_) => unwrap!(models::REVERB.try_into().ok()),
                _ => continue,
            };
            let switch = Command::SwitchEffect {
                model: selected,
                is_on: true,
            };
            if writer.send(&switch).await? {
                status.send(Status::Done(switch)).await;
            }
            // Makes sure that we show what the amp made of it.
            tone_changed.signal(());
        }
    };
    match select(receive, send).await {
        Either::First(never) => never,
        Either::Second(result) => result,
    }
}

fn log(message: &Message) {
    match message {
        Message::Tone(tone) => {
            info!("The amp's tone is {}", tone.name.as_str());
            for effect in &tone.effects {
                info!("  {}: {}", effect.model.as_str(), effect.is_on);
            }
        }
        Message::Done { .. } => {}
        _ => info!("The amp says {}", Debug2Format(message)),
    }
}

/// Matches the amp's replies to our commands. There's only one at a time.
#[derive(Default)]
struct Exchange {
    request: RefCell<Option<Request>>,
    replied: Signal<NoopRawMutex, ()>,
    /// The last tone, the way that the amp sent it.
    tone: RefCell<Vec<u8, MAX_TONE_LEN>>,
    firmware: Cell<Option<u32>>,
}

/// Something that the amp replies to.
#[derive(Debug)]
enum Request {
    Command(Command),
    /// A part of a tone that we're storing.
    Part,
}

impl Request {
    fn is_answered_by(&self, message: &Message) -> bool {
        match self {
            Self::Command(command) => command.is_answered_by(message),
            Self::Part => *message == Message::Done { subcommand: UPLOAD },
        }
    }
}

impl Exchange {
    /// Returns the request that a message is the reply to, if we're waiting for
    /// it.
    fn receive(&self, message: &Message) -> Option<Request> {
        if let Message::Firmware(firmware) = message {
            self.firmware.set(Some(*firmware));
        }
        let answered = self
            .request
            .borrow_mut()
            .take_if(|request| request.is_answered_by(message));
        if answered.is_some() {
            self.replied.signal(());
        }
        answered
    }

    fn keep_tone(&self, tone: &[u8]) {
        let mut kept = self.tone.borrow_mut();
        kept.clear();
        // It came from a buffer of the same size.
        unwrap!(kept.extend_from_slice(tone).ok());
    }
}

struct Writer<'a> {
    client: &'a GattClient<'a, BleController, DefaultPacketPool, SERVICES_MAX>,
    connection: &'a Connection<'a, DefaultPacketPool>,
    write: &'a Characteristic<[u8]>,
    encoder: Encoder,
    exchange: &'a Exchange,
}

impl Writer<'_> {
    /// Sends a command, and waits for the reply if there should be one. Returns
    /// whether it came.
    async fn send(&mut self, command: &Command) -> Result<bool, BleError> {
        let block = self.encoder.encode(command);
        let request = command
            .has_reply()
            .then(|| Request::Command(command.clone()));
        self.send_block(&block, request).await
    }

    /// Stores the settings in use as a preset, and switches to it. Returns
    /// whether that worked.
    async fn save(&mut self, preset: NonZeroU8) -> Result<bool, BleError> {
        // There's more in a tone than we keep track of.
        if !self.send(&Command::GetTone).await? {
            return Ok(false);
        }
        let upload = self
            .exchange
            .firmware
            .get()
            .and_then(|firmware| Upload::new(&self.exchange.tone.borrow(), preset, firmware));
        let Some(upload) = upload else {
            warn!("Can't store this tone");
            return Ok(false);
        };
        let mut index = 0;
        while let Some(block) = self.encoder.encode_part(&upload, index) {
            if !self.send_block(&block, Some(Request::Part)).await? {
                return Ok(false);
            }
            index += 1;
        }

        // Selecting the preset replaces the settings in use, so first make sure
        // that they aren't lost.
        if !self.send(&Command::GetStoredTone(preset)).await? {
            return Ok(false);
        }
        if !upload.is_same(&self.exchange.tone.borrow()) {
            warn!("The amp didn't store the tone");
            return Ok(false);
        }
        self.send(&Command::SetHardwarePreset(preset)).await
    }

    async fn send_block(
        &mut self,
        block: &Block,
        request: Option<Request>,
    ) -> Result<bool, BleError> {
        let has_reply = request.is_some();
        self.exchange.replied.reset();
        *self.exchange.request.borrow_mut() = request;

        // The header of a write takes up three bytes.
        let max_len = usize::from(self.connection.att_mtu()) - 3;
        for part in block.chunks(max_len) {
            self.write(part).await?;
        }

        if !has_reply {
            return Ok(true);
        }
        let reply = with_timeout(REPLY_TIMEOUT, self.exchange.replied.wait()).await;
        if reply.is_err() {
            let request = self.exchange.request.take();
            warn!("No reply to {}", Debug2Format(&request));
        }
        Ok(reply.is_ok())
    }

    /// Writes without asking for a response if the amp allows that. The
    /// projects that support the Spark 40 all do it that way.
    async fn write(&self, data: &[u8]) -> Result<(), BleError> {
        let has_no_response = [CharacteristicProp::WriteWithoutResponse];
        if self.write.props.any(&has_no_response) {
            self.client
                .write_characteristic_without_response(self.write, data)
                .await
        } else {
            self.client.write_characteristic(self.write, data).await
        }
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
