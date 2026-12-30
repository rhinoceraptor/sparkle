//! Finds Spark amps, stays connected to up to two of them, and exchanges messages
//! with them.

use core::cell::{Cell, RefCell};
use core::future::pending;
use core::num::NonZeroU8;

use amp_list::{AmpList, LINKS, Report, Search};
use defmt::{Debug2Format, info, unwrap, warn};
use embassy_futures::select::{Either, Either3, Either4, select, select_array, select3, select4};
use embassy_sync::blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex};
use embassy_sync::channel::Sender;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use heapless::Vec;
use spark_protocol::{
    Block, Command, Decoder, Encoder, MAX_TONE_LEN, Message, UPLOAD, Upload, models,
};
use trouble_host::prelude::*;
use ui::{Status, Update};

use crate::commands::Requests;
use crate::radio::BleController;

const SERVICE: u16 = 0xFFC0;
const WRITE_CHARACTERISTIC: u16 = 0xFFC1;
const NOTIFY_CHARACTERISTIC: u16 = 0xFFC2;

/// The links, and one that may still be disconnecting.
const CONNECTIONS_MAX: usize = LINKS + 1;
const L2CAP_CHANNELS_MAX: usize = 2; // Signalling and ATT
const SERVICES_MAX: usize = 1;

/// It normally takes a fraction of a second. Nothing else can be connected in the
/// meantime.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_secs(1);
/// A tone takes the longest, at almost a second.
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);
/// How often to ask for what we have to know about an amp. A Spark 40 that was
/// just turned on ignored us for more than six seconds.
const FIRST_ATTEMPTS: usize = 10;
/// How long to wait after turning a dial, before checking what the amp made of
/// it. It doesn't reply to that, and reading a tone holds up other commands.
const SETTLE_TIME: Duration = Duration::from_secs(1);
const EXPIRE_INTERVAL: Duration = Duration::from_secs(1);

type BleError = BleHostError<<BleController as embedded_io::ErrorType>::Error>;
type BleStack<'a> = Stack<'a, BleController, DefaultPacketPool>;
type Selection = Signal<CriticalSectionRawMutex, usize>;
type Updates = Sender<'static, CriticalSectionRawMutex, Update, 4>;
type AmpConnection<'a> = Connection<'a, DefaultPacketPool>;

pub async fn run(
    controller: BleController,
    requests: &[Requests; LINKS],
    selection: &Selection,
    updates: Updates,
) -> ! {
    // Any address will do, as long as the top two bits are set.
    let address = Address::random([0xB4, 0xE6, 0x2D, 0xB2, 0x1B, 0xF6]);
    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> =
        HostResources::new();
    let stack = trouble_host::new(controller, &mut resources)
        .set_random_address(address)
        .build();
    let mut runner = stack.runner();
    let finder = AmpFinder::default();
    let connections = Connections::default();

    let host = runner.run_with_handler(&finder);
    let links = select_array(core::array::from_fn::<_, LINKS, _>(|link| {
        run_link(
            &stack,
            &finder,
            &connections,
            link,
            &requests[link],
            updates,
        )
    }));
    let manage = select3(
        connect(stack.central(), &finder, &connections, updates),
        finder.select(selection, updates),
        finder.publish(updates),
    );
    match select3(host, links, manage).await {
        Either3::First(result) => {
            defmt::panic!("BLE host stopped: {:?}", result)
        }
        _ => defmt::unreachable!(),
    }
}

/// New connections, on their way to the links that use them.
#[derive(Default)]
struct Connections<'a>([Signal<NoopRawMutex, (Address, AmpConnection<'a>)>; LINKS]);

/// Looks for amps, and connects to the ones that have a link. Only one of these
/// can be done at a time, and only one amp can be connected to at a time.
async fn connect<'a>(
    mut central: Central<'a, BleController, DefaultPacketPool>,
    finder: &AmpFinder,
    connections: &Connections<'a>,
    updates: Updates,
) -> ! {
    loop {
        let (link, address) = match finder.wait_for_amp(&mut central).await {
            Ok(found) => found,
            Err(error) => {
                warn!("Can't look for amps: {:?}", error);
                Timer::after(RETRY_DELAY).await;
                continue;
            }
        };
        let reporter = Reporter {
            finder,
            updates,
            link,
            address,
        };

        // This can't be interrupted by selecting another amp. A connection that's
        // made just as we give up on it could be left open.
        info!("Link {}: connecting to {:?}", link, address);
        reporter.send(Status::Connecting).await;
        let is_alone = finder.amps.borrow().search() == Search::Constant;
        match open(&mut central, address, is_alone).await {
            // It's dropped if the link was given to another amp.
            Ok(connection) if reporter.is_current() => {
                finder.set_connected(link, true);
                connections.0[link].signal((address, connection));
            }
            Ok(_) => {}
            Err(error) => {
                warn!("Link {}: couldn't connect: {:?}", link, error);
                reporter.send(Status::Waiting).await;
                Timer::after(RETRY_DELAY).await;
            }
        }
    }
}

async fn open<'a>(
    central: &mut Central<'a, BleController, DefaultPacketPool>,
    address: Address,
    is_alone: bool,
) -> Result<AmpConnection<'a>, BleError> {
    let accept = [address];
    let scan_config = if is_alone {
        ScanConfig::default()
    } else {
        // Leaves time for the other connection.
        scan_config(Duration::from_millis(100), Duration::from_millis(50))
    };
    let config = ConnectConfig {
        // The amps ask for longer intervals once connected. Insisting on a shorter
        // one only makes replies about 20 ms faster.
        connect_params: RequestedConnParams {
            min_connection_interval: Duration::from_micros(7_500),
            max_connection_interval: Duration::from_millis(15),
            supervision_timeout: Duration::from_secs(4),
            ..Default::default()
        },
        scan_config: ScanConfig {
            filter_accept_list: &accept,
            ..scan_config
        },
    };
    with_timeout(CONNECT_TIMEOUT, central.connect(&config))
        .await
        .map_err(|_| Error::Timeout)?
}

fn scan_config(interval: Duration, window: Duration) -> ScanConfig<'static> {
    ScanConfig {
        interval,
        window,
        ..Default::default()
    }
}

/// Talks to the amps that a link gets connected to, one after the other.
async fn run_link(
    stack: &BleStack<'_>,
    finder: &AmpFinder,
    connections: &Connections<'_>,
    link: usize,
    requests: &Requests,
    updates: Updates,
) -> ! {
    loop {
        let (address, connection) = connections.0[link].wait().await;
        let reporter = Reporter {
            finder,
            updates,
            link,
            address,
        };
        let replaced = async {
            while reporter.is_current() {
                finder.replaced[link].wait().await;
            }
        };
        match select(session(stack, &connection, requests, &reporter), replaced).await {
            Either::First(Ok(())) => {}
            Either::First(Err(error)) => warn!("Link {}: session ended: {:?}", link, error),
            Either::Second(()) => info!("Link {}: replaced by another amp", link),
        }
        // Otherwise the link is waiting for the other amp already.
        if reporter.is_current() {
            finder.set_connected(link, false);
        }
        reporter.send(Status::Waiting).await;
    }
}

/// Passes on what happens with an amp, for as long as it has the link.
struct Reporter<'a> {
    finder: &'a AmpFinder,
    updates: Updates,
    link: usize,
    address: Address,
}

impl Reporter<'_> {
    fn is_current(&self) -> bool {
        self.finder.amps.borrow().link(self.address) == Some(self.link)
    }

    async fn send(&self, status: Status) {
        if self.is_current() {
            self.updates.send(Update::Link(self.link, status)).await;
        }
    }
}

/// Talks to an amp until the connection is lost.
async fn session(
    stack: &BleStack<'_>,
    connection: &AmpConnection<'_>,
    requests: &Requests,
    status: &Reporter<'_>,
) -> Result<(), BleError> {
    info!("Link {}: connected, looking for the service", status.link);
    let talk = async {
        let client =
            GattClient::<_, DefaultPacketPool, SERVICES_MAX>::new(stack, connection).await?;
        // The client's task has to run for any of its other methods to finish.
        match select(client.task(), talk(&client, connection, requests, status)).await {
            Either::First(result) | Either::Second(result) => result,
        }
    };
    // Events come first, so that the reason for a disconnection is logged before
    // the client's error ends the session.
    match select(handle_events(stack, connection), talk).await {
        Either::First(never) => never,
        Either::Second(result) => result,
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
    requests: &Requests,
    status: &Reporter<'_>,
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

    info!("Link {}: ready", status.link);
    status.send(Status::Connected).await;

    let exchange = Exchange::default();
    // Another preset was selected on the amp, so there's a new tone.
    let tone_changed = Signal::<NoopRawMutex, ()>::new();
    // We ignored a tone, and haven't asked for another one yet.
    let is_tone_missed = Cell::new(false);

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
                        log(status.link, &message);
                        let is_stored =
                            matches!(answered, Some(Request::Command(Command::GetStoredTone(_))));
                        // This would move a dial back that was turned in the
                        // meantime, or be from the previous preset. We'll ask
                        // again later.
                        let is_changing = tone_changed.signaled() || !requests.commands.is_empty();
                        let is_outdated = is_tone && !is_stored && is_changing;
                        if is_outdated {
                            is_tone_missed.set(true);
                        }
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
            // An amp that was just turned on may not reply for the first few seconds.
            for _ in 0..FIRST_ATTEMPTS {
                if writer.send(&command).await? {
                    break;
                }
            }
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
            if is_tone_missed.take() {
                check_at = Some(Instant::now() + SETTLE_TIME);
            }
            if !is_done {
                status.send(Status::Failed(command)).await;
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

fn log(link: usize, message: &Message) {
    match message {
        Message::Tone(tone) => {
            info!("Link {}: the tone is {}", link, tone.name.as_str());
            for effect in &tone.effects {
                info!("  {}: {}", effect.model.as_str(), effect.is_on);
            }
        }
        // There are too many of the second.
        Message::Done { .. } | Message::Tuner(_) => {}
        _ => info!("Link {}: the amp says {}", link, Debug2Format(message)),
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
    /// How hard to look may have changed.
    search_changed: Signal<NoopRawMutex, ()>,
    /// An amp that we want to connect to was seen.
    seen: Signal<NoopRawMutex, Address>,
    /// A link may have been given to another amp.
    replaced: [Signal<NoopRawMutex, ()>; LINKS],
}

impl AmpFinder {
    /// Looks for amps until there's one to connect to. Returns its link too.
    async fn wait_for_amp(
        &self,
        central: &mut Central<'_, BleController, DefaultPacketPool>,
    ) -> Result<(usize, Address), BleError> {
        loop {
            let search = self.amps.borrow().search();
            let config = match search {
                Search::Constant => ScanConfig::default(),
                Search::Often => {
                    scan_config(Duration::from_millis(200), Duration::from_millis(100))
                }
                Search::Sometimes => {
                    scan_config(Duration::from_millis(500), Duration::from_millis(50))
                }
                Search::Rarely => scan_config(Duration::from_secs(1), Duration::from_millis(50)),
            };
            // Only what's seen from now on counts.
            self.seen.reset();
            let scan = Scanner::new(central).scan(&config).await?;
            let found = loop {
                match select(self.seen.wait(), self.search_changed.wait()).await {
                    Either::First(address) => {
                        let link = self.amps.borrow().wanted_link(address);
                        if let Some(link) = link {
                            break Some((link, address));
                        }
                    }
                    Either::Second(()) => {
                        if self.amps.borrow().search() != search {
                            break None;
                        }
                    }
                }
            };
            // Connecting isn't possible while scanning.
            scan.stop().await;
            if let Some(found) = found {
                return Ok(found);
            }
        }
    }

    fn set_connected(&self, link: usize, is_connected: bool) {
        self.amps
            .borrow_mut()
            .set_connected(link, is_connected, now());
        self.search_changed.signal(());
    }

    /// Switches to the amps that are tapped.
    async fn select(&self, selection: &Selection, updates: Updates) -> ! {
        loop {
            let slot = selection.wait().await;
            let selected = self.amps.borrow_mut().select(slot);
            let Some(selected) = selected else {
                continue;
            };
            if selected.is_new {
                self.replaced[selected.link].signal(());
                // Before this link is shown, so that the previous amp isn't.
                updates
                    .send(Update::Link(selected.link, Status::Waiting))
                    .await;
            }
            self.search_changed.signal(());
            self.changed.signal(());
        }
    }

    /// Keeps the amps on the display up to date.
    async fn publish(&self, updates: Updates) -> ! {
        self.changed.signal(());
        loop {
            // Checks now and then whether any have gone.
            let changed = with_timeout(EXPIRE_INTERVAL, self.changed.wait()).await;
            let expired = self.amps.borrow_mut().expire(now());
            if changed.is_ok() || expired {
                let update = {
                    let amps = self.amps.borrow();
                    Update::Amps {
                        names: amps.names(),
                        selected: amps.selected_slot(),
                        link: amps.selected_link(),
                    }
                };
                updates.send(update).await;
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
            if amps.wanted_link(address).is_some() {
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
