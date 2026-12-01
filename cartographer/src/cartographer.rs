#![forbid(unsafe_code)]
#![warn(clippy::pedantic)]

// Importa i canali multi-produttore/multi-consumatore e la macro `select!` di Crossbeam
// per ascoltare contemporaneamente l'Admiralty e i comandi utente senza bloccarsi
use crossbeam_channel::{Receiver, Sender, select};
// ogni log userà il target "cartographer"
use log::{debug, info, warn};
use std::collections::BTreeMap;
// Importa il trait `Write` per formattare stringhe in memoria (`writeln!(out, ...)`)
use std::fmt::Write as _;
// Importa i tratti e le funzioni di I/O per leggere `stdin` e scrivere su `stdout`/stream generici
use std::io::{self, BufRead, Write};
use std::thread;

// ============================================================================
// 1. TIPI DEL PROTOCOLLO (da sostituire con il crate condiviso del WG)
// ============================================================================

// Modulo provvisorio che rispecchia i tipi condivisi definiti in `protocol.tex`
pub mod protocol {
    use super::BTreeMap;

    // Identificativo di una nave
    #[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
    pub struct ShipId(pub u8);

    // Identificativo di un'isola
    #[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
    pub struct IslandId(pub u8);

    pub type Round = u32;
    pub type Seed = u64;

    // Coordinate su una griglia esagonale
    #[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
    pub struct Cell {
        pub q: i32,
        pub r: i32,
    }

    impl Cell {
        #[must_use]
        pub const fn new(q: i32, r: i32) -> Self {
            Self { q, r }
        }

        // Calcolo della terza coordinata
        #[must_use]
        pub const fn s(self) -> i32 {
            -self.q - self.r
        }

        // Distanza tra 2 celle
        #[must_use]
        pub const fn distance(self, other: Self) -> u32 {
            let dq = self.q.abs_diff(other.q);
            let dr = self.r.abs_diff(other.r);
            let ds = self.s().abs_diff(other.s());
            (dq + dr + ds) / 2
        }
    }

    #[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
    pub enum Direction {
        East,
        NorthEast,
        NorthWest,
        West,
        SouthWest,
        SouthEast,
    }

    impl Direction {
        // Etichette per capire l'intestazione della mappa
        #[must_use]
        pub const fn label(self) -> &'static str {
            match self {
                Self::East => "E ->",
                Self::NorthEast => "NE /",
                Self::NorthWest => "NW \\",
                Self::West => "W <-",
                Self::SouthWest => "SW /",
                Self::SouthEast => "SE \\",
            }
        }
    }

    #[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
    pub enum Terrain {
        Clear,
        Rock,
        Island(IslandId),
        Cliff,
    }

    // ;pdalità della gestione dei turni gestita dall'Admiralty
    #[derive(Copy, Clone, PartialEq, Eq, Debug)]
    pub enum TurnMode {
        Sequential,
        Simultaneous,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
    pub enum Axis {
        Q,
        R,
        S,
    }

    // Limiti superiore e inferiore di HalfPlane
    #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
    pub enum Bound {
        AtLeast(i32),
        AtMost(i32),
    }

    #[non_exhaustive]
    #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
    pub enum Clue {
        Within { centre: Cell, radius: u32 },
        Beyond { centre: Cell, radius: u32 },
        HalfPlane { axis: Axis, bound: Bound },
        Nearer { a: Cell, b: Cell },
    }

    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Delivered {
        pub round: Round,
        pub clues: Vec<Clue>,
        pub text: String,
        pub from: ShipId,
    }

    /// Stato completo di una singola nave visibile solo allo spettatore privilegiato.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct ShipSpectatorInfo {
        pub id: ShipId,
        pub position: Cell,
        pub hull: u32,
        pub max_hull: u32,
        pub afloat: bool,
        pub moored_at: Option<IslandId>,
        pub ally: Option<ShipId>,
        pub clues_held: Vec<Clue>,
        pub full_strength_clue_count: usize,
    }

    /// Stato completo del mondo inviato dall'Admiralty al Cartographer.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct SpectatorView {
        pub archipelago_radius: u32,
        pub terrain: BTreeMap<Cell, Terrain>,
        pub treasure: Cell,
        pub wind: Direction,
        pub ships: BTreeMap<ShipId, ShipSpectatorInfo>,
        pub island_clues: BTreeMap<IslandId, Clue>,
        pub relayed_mail: Vec<(ShipId, Delivered)>,
    }

    #[non_exhaustive]
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum Event {
        Moved {
            ship: ShipId,
            from: Cell,
            to: Cell,
        },
        HitRock {
            ship: ShipId,
            at: Cell,
            damage: u32,
        },
        Moored {
            ship: ShipId,
            island: IslandId,
        },
        ClueGranted {
            ship: ShipId,
            island: IslandId,
        },
        Bombarded {
            attacker: ShipId,
            target: ShipId,
            hit: bool,
            damage: u32,
        },
        Sunk {
            ship: ShipId,
            killer: Option<ShipId>,
        },
        AllianceFormed {
            a: ShipId,
            b: ShipId,
        },
        AllianceBroken {
            by: ShipId,
            former_ally: ShipId,
        },
        Declared {
            ship: ShipId,
            at: Cell,
            correct: bool,
        },
        Held {
            ship: ShipId,
        },
    }

    /// Messaggi ricevuti dal Cartographer (Admiralty -> Cartographer).
    #[non_exhaustive]
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum AdmiraltyToCartographer {
        State {
            round: Round,
            state: SpectatorView,
            events: Vec<Event>,
            mode: TurnMode,
        },
    }

    /// Comandi privilegiati inviati dal Cartographer (Cartographer -> Admiralty).
    #[non_exhaustive]
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum CartographerToAdmiralty {
        Pause,
        Resume,
        Step,
        SetMode { mode: TurnMode },
        SetDeadline { deadline_ms: u32 },
        ExpireTurn { ship: ShipId },
        Dump,
    }
}

use protocol::{
    AdmiraltyToCartographer, CartographerToAdmiralty, Cell, Event, IslandId, Round, ShipId,
    SpectatorView, Terrain, TurnMode,
};

// ============================================================================
// 2. COMANDI UTENTE E PARSER DETERMINISTICO
// ============================================================================

// Comandi digitabili dall'utente sul cmd del Cartographer
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UserCommand {
    // Inoltra un comando di controllo all'Admiralty
    Control(CartographerToAdmiralty),
    // Ispeziona localmente i dettagli di una nave specifica
    InspectShip(ShipId),
    // Ispeziona localmente i dettagli di un'isola specifica
    InspectIsland(IslandId),
    // Ristampa l'ultimo stato ricevuto senza contattare l'Admiralty
    Redraw,
    // Mostra l'elenco dei comandi disponibili
    Help,
    // Termina il loop del Cartographer (il gioco prosegue comunque senza di lui)
    Quit,
}

// Errori di parsing dell'input da riga di comando
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ParseCommandError {
    Empty,
    UnknownCommand(String),
    MissingArgument(&'static str),
    InvalidArgument(&'static str),
}

// Formattazione degli errori di parsing
impl std::fmt::Display for ParseCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "comando vuoto"),
            Self::UnknownCommand(cmd) => write!(f, "comando sconosciuto: '{cmd}' (digita 'help')"),
            Self::MissingArgument(arg) => write!(f, "argomento mancante: {arg}"),
            Self::InvalidArgument(arg) => write!(f, "argomento non valido: {arg}"),
        }
    }
}

/// Converte una riga di testo inserita dall'utente in un `UserCommand`
///
/// # Errors
/// Restituisce `ParseCommandError` se la stringa è vuota, sconosciuta o ha parametri malformati
pub fn parse_user_command(line: &str) -> Result<UserCommand, ParseCommandError> {
    // Divisione della riga in un vettore di token
    let parts: Vec<&str> = line.split_whitespace().collect();
    // Estrazione del primo
    let Some(&cmd) = parts.first() else {
        return Err(ParseCommandError::Empty);
    };

    // Comando in minuscolo
    match cmd.to_ascii_lowercase().as_str() {
        "pause" | "p" => Ok(UserCommand::Control(CartographerToAdmiralty::Pause)),
        "resume" | "r" => Ok(UserCommand::Control(CartographerToAdmiralty::Resume)),
        "step" | "s" => Ok(UserCommand::Control(CartographerToAdmiralty::Step)),
        "dump" | "d" => Ok(UserCommand::Control(CartographerToAdmiralty::Dump)),
        "redraw" | "view" => Ok(UserCommand::Redraw),
        "help" | "h" | "?" => Ok(UserCommand::Help),
        "quit" | "exit" | "q" => Ok(UserCommand::Quit),
        // Cambio di modalita da sequenziale a simultanea
        "mode" => {
            let arg = parts.get(1).ok_or(ParseCommandError::MissingArgument("<seq|sim>"))?;
            let mode = match arg.to_ascii_lowercase().as_str() {
                "seq" | "sequential" => TurnMode::Sequential,
                "sim" | "simultaneous" => TurnMode::Simultaneous,
                _ => return Err(ParseCommandError::InvalidArgument("usa 'seq' o 'sim'")),
            };
            Ok(UserCommand::Control(CartographerToAdmiralty::SetMode {
                mode,
            }))
        }
        // Modifica della deadline
        "deadline" => {
            let arg = parts.get(1).ok_or(ParseCommandError::MissingArgument("<ms>"))?;
            let deadline_ms = arg.parse::<u32>().map_err(|_| ParseCommandError::InvalidArgument("ms deve essere u32"))?;
            Ok(UserCommand::Control(CartographerToAdmiralty::SetDeadline {
                deadline_ms,
            }))
        }
        // Terminazione forzata del turno di una nave
        "expire" => {
            let arg = parts.get(1).ok_or(ParseCommandError::MissingArgument("<ship_id>"))?;
            let id = arg.parse::<u8>().map_err(|_| ParseCommandError::InvalidArgument("ship_id deve essere u8"))?;
            Ok(UserCommand::Control(CartographerToAdmiralty::ExpireTurn {
                ship: ShipId(id),
            }))
        }
        // Ispezione locale di una nave
        "ship" => {
            let arg = parts.get(1).ok_or(ParseCommandError::MissingArgument("<ship_id>"))?;
            let id = arg.parse::<u8>().map_err(|_| ParseCommandError::InvalidArgument("ship_id deve essere u8"))?;
            Ok(UserCommand::InspectShip(ShipId(id)))
        }
        // Ispezione locale di un'siola
        "island" => {
            let arg = parts.get(1).ok_or(ParseCommandError::MissingArgument("<island_id>"))?;
            let id = arg.parse::<u8>().map_err(|_| ParseCommandError::InvalidArgument("island_id deve essere u8"))?;
            Ok(UserCommand::InspectIsland(IslandId(id)))
        }
        other => Err(ParseCommandError::UnknownCommand(other.to_owned())),
    }
}

// ============================================================================
// 3. MOTORE DI RENDERING ESAGONALE E ISPEZIONE STATO
// ============================================================================

// Ultimo stato ricevuto dall'Admiralty
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ObservedSnapshot {
    pub round: Round,
    pub mode: TurnMode,
    pub state: SpectatorView,
    pub events: Vec<Event>,
}

// Crea una stringa che mostra intestazione, mappa, navi, eventi del round e messaggi
#[must_use]
pub fn render_snapshot(snap: &ObservedSnapshot) -> String {
    let mut out = String::new();

    // Round corrente, modalità, direzione del vento e coordinate del tesoro
    let _ = writeln!(out,"==========================================================================");
    let _ = writeln!(out," CARTOGRAPHER VIEW | Round: {:>3} | Mode: {:?} | Wind: {} | Treasure: ({},{})",
    snap.round,snap.mode,snap.state.wind.label(),snap.state.treasure.q,snap.state.treasure.r);
    let _ = writeln!(out,"==========================================================================");

    // Creazione grafica della mappa
    render_hex_grid(snap, &mut out);

    // Tabella riassuntiva delle navi
    let _ = writeln!(out,"--------------------------------------------------------------------------");
    let _ = writeln!(out, "FLOTTA:");
    for (&ship_id, info) in &snap.state.ships {
        let status = if info.afloat { "AFLOAT" } else { "SUNK  " };
        let moored = info.moored_at.map_or_else(|| "-".to_owned(), |id| format!("I{}", id.0));
        let ally = info.ally.map_or_else(|| "-".to_owned(), |id| format!("S{}", id.0));
        let _ = writeln!(out, "  Ship {} [{}] Pos=({:>3},{:>3}) Hull={}/{} Moored={:<3} Ally={:<3} Clues={} (Full={})",
            ship_id.0, status, info.position.q, info.position.r, info.hull, info.max_hull, moored, ally, info.clues_held.len(), info.full_strength_clue_count);
    }

    // Eventi del round
    if !snap.events.is_empty() {
        let _ = writeln!(out, "--------------------------------------------------------------------------");
        let _ = writeln!(out, "EVENTI DEL ROUND {}:", snap.round);
        for ev in &snap.events {
            let _ = writeln!(out, "  - {ev:?}");
        }
    }

    // Messaggi tra le navi
    if !snap.state.relayed_mail.is_empty() {
        let _ = writeln!(out, "--------------------------------------------------------------------------");
        let _ = writeln!(out, "MESSAGGI RELAYED ({}):", snap.state.relayed_mail.len());
        for (to, msg) in &snap.state.relayed_mail {
            let _ = writeln!(out, "  S{} -> S{}: clues={} text={:?}", msg.from.0, to.0, msg.clues.len(), msg.text);
        }
    }

    out
}

// Disegna la mappa riga per riga
fn render_hex_grid(snap: &ObservedSnapshot, out: &mut String) {
    let radius = i32::try_from(snap.state.archipelago_radius).unwrap_or(i32::MAX);
    // In caso di mappa enorme non la stampo una a una
    if radius > 25 {
        let _ = writeln!(out, "[Mappa con raggio {radius} > 25: griglia ASCII omessa, usa 'ship <id>' o 'island <id>']");
        return;
    }

    // Trovo se una cella è occupata da una nave
    let mut ship_at_cell: BTreeMap<Cell, ShipId> = BTreeMap::new();
    for (&ship_id, info) in &snap.state.ships {
        if info.afloat {
            ship_at_cell.insert(info.position, ship_id);
        }
    }

    for r in -radius..=radius {
        // Forma esagonale simmetrica
        let indent = usize::try_from(r.unsigned_abs()).unwrap_or(0);
        let _ = write!(out, "{:indent$}", "");

        let q_min = (-radius).max(-r - radius);
        let q_max = radius.min(-r + radius);
        for q in q_min..=q_max {
            let cell = Cell::new(q, r);
            // Converto il contenuto in un simbolo di 2 caratteri
            let token = format_cell_token(cell, &snap.state, &ship_at_cell);
            let _ = write!(out, "{token} ");
        }
        out.push('\n');
    }

    // Legenda
    let _ = writeln!(out, "Legenda: [0..5]=Nave | [X!]=Tesoro | [I#]=Isola | [##]=Scogliera | [^^]=Scoglio | [ .]=Mare");
}

// Scelta del simbolo di una cella
fn format_cell_token(
    cell: Cell,
    state: &SpectatorView,
    ship_at_cell: &BTreeMap<Cell, ShipId>,
) -> String {
    // Nave
    if let Some(&ship_id) = ship_at_cell.get(&cell) {
        if cell == state.treasure {
            return format!("{}!", ship_id.0);
        }
        return format!("S{}", ship_id.0);
    }
    // Tesoro
    if cell == state.treasure {
        return "X!".to_owned();
    }
    match state.terrain.get(&cell) {
        Some(Terrain::Island(id)) => format!("I{}", id.0),
        Some(Terrain::Cliff) => "##".to_owned(),
        Some(Terrain::Rock) => "^^".to_owned(),
        Some(Terrain::Clear) | None => " .".to_owned(),
    }
}

// Dettagli di una nave
#[must_use]
pub fn inspect_ship(snap: &ObservedSnapshot, ship: ShipId) -> String {
    match snap.state.ships.get(&ship) {
        Some(info) => format!(
            "Ispezione Ship {} (Round {}):\n  Stato: {}\n  Posizione: ({}, {})\n  Scafo: {}/{}\n  Ormeggiata a: {:?}\n  Alleato: {:?}\n  Indizi posseduti ({} totali, {} full-strength): {:?}",
            ship.0, snap.round, if info.afloat { "A galla" } else { "Affondata" }, info.position.q, info.position.r, info.hull,
            info.max_hull, info.moored_at, info.ally, info.clues_held.len(), info.full_strength_clue_count, info.clues_held),
        None => format!("Nessuna nave trovata con ID {}", ship.0),
    }
}

// dettagli di un'isola
#[must_use]
pub fn inspect_island(snap: &ObservedSnapshot, island: IslandId) -> String {
    let cells: Vec<(i32, i32)> = snap.state.terrain.iter().filter_map(|(&cell, &t)| {
        if t == Terrain::Island(island) {
            Some((cell.q, cell.r))
        } else {
            None
        }
    }).collect();

    let clue = snap.state.island_clues.get(&island);
    let moored_ships: Vec<u8> = snap.state.ships.values().filter(|s| s.afloat && s.moored_at == Some(island)).map(|s| s.id.0).collect();

    format!(
        "Ispezione Island {} (Round {}):\n  Celle footprint: {:?}\n  Indizio reale assegnato: {:?}\n  Navi attualmente ormeggiate: {:?}",
        island.0, snap.round, cells, clue, moored_ships
    )
}

// ============================================================================
// 4. COMPONENTE CARTOGRAPHER E LOOP EVENT-DRIVEN (CROSSBEAM SELECT)
// ============================================================================

// Opzioni avvio Cartographer
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CartographerConfig {
    // Se `true`, stampa automaticamente la mappa ad ogni nuovo stato ricevuto
    pub auto_render: bool,
    // Se `true`, invia subito `Pause` all'avvio 
    pub start_paused: bool,
}

impl Default for CartographerConfig {
    fn default() -> Self {
        Self {
            auto_render: true,
            start_paused: false,
        }
    }
}

// Spettatore privilegiato
pub struct Cartographer {
    // Canale in ingresso dall'Admiralty
    from_admiralty: Receiver<AdmiraltyToCartographer>,
    // Canale in uscita verso Admiralty
    to_admiralty: Sender<CartographerToAdmiralty>,
    // Canale in ingresso dai comandi utente
    user_commands: Receiver<UserCommand>,
    // Ultimo snapshot ricevuto
    latest_snapshot: Option<ObservedSnapshot>,
    // Configurazione attiva
    config: CartographerConfig,
}

impl Cartographer {
    // Crea un nuovo `Cartographer` collegato ai canali dell'Admiralty e a un
    // canale di comandi utente (es. alimentato da un thread lettore su `stdin`)
    #[must_use]
    pub const fn new(
        from_admiralty: Receiver<AdmiraltyToCartographer>,
        to_admiralty: Sender<CartographerToAdmiralty>,
        user_commands: Receiver<UserCommand>,
        config: CartographerConfig,
    ) -> Self {
        Self {
            from_admiralty,
            to_admiralty,
            user_commands,
            latest_snapshot: None,
            config,
        }
    }

    // Ultimo snapshot
    #[must_use]
    pub const fn latest_snapshot(&self) -> Option<&ObservedSnapshot> {
        self.latest_snapshot.as_ref()
    }

    // Ascolto sia Admiralty sia l'utente
    pub fn run<W: Write>(&mut self, out: &mut W) {
        info!(target: "cartographer", "Cartographer avviato");

        if self.config.start_paused {
            self.send_control(CartographerToAdmiralty::Pause, out);
        }

        loop {
            select! {
                // Arrivato un nuovo stato dall'Admiralty
                recv(self.from_admiralty) -> msg => {
                    match msg {
                        Ok(AdmiraltyToCartographer::State { round, state, events, mode }) => {
                            info!(target: "cartographer", "Ricevuto stato completo: round={round}, mode={mode:?}, events={}", events.len());
                            let snap = ObservedSnapshot {
                                round,
                                mode,
                                state,
                                events,
                            };
                            if self.config.auto_render {
                                let _ = writeln!(out, "{}", render_snapshot(&snap));
                                let _ = out.flush();
                            }
                            self.latest_snapshot = Some(snap);
                        }
                        // Se chiudo il canale con l'Admiralty finisco la partita
                        Err(_) => {
                            info!(target: "cartographer", "Canale Admiralty chiuso: partita terminata.");
                            let _ = writeln!(out, "[Cartographer] Partita terminata.");
                            let _ = out.flush();
                            break;
                        }
                    }
                }
                // Comando utente
                recv(self.user_commands) -> cmd => {
                    if let Ok(user_cmd) = cmd {
                        // Se Quit termino la partita
                        if !self.handle_user_command(user_cmd, out) {
                            break;
                        }
                    } else {
                        // Se chiudo stdin il Cartographer aspetterà che si chiude il canale con Admiralty per finire la partita
                        debug!(target: "cartographer", "Canale comandi utente chiuso; proseguo in sola osservazione.");
                        while let Ok(AdmiraltyToCartographer::State { round, state, events, mode }) = self.from_admiralty.recv() {
                            let snap = ObservedSnapshot { round, mode, state, events };
                            if self.config.auto_render {
                                let _ = writeln!(out, "{}", render_snapshot(&snap));
                                let _ = out.flush();
                            }
                            self.latest_snapshot = Some(snap);
                        }
                        break;
                    }
                }
            }
        }

        info!(target: "cartographer", "Cartographer terminato");
    }

    // Esecuzione del comando utente
    fn handle_user_command<W: Write>(&self, cmd: UserCommand, out: &mut W) -> bool {
        match cmd {
            // Invio il comando all'Admiralty
            UserCommand::Control(ctrl) => {
                self.send_control(ctrl, out);
            }
            // Ispezione della nave all'ultimo snapshot salvato
            UserCommand::InspectShip(ship_id) => {
                let text = self.latest_snapshot.as_ref().map_or_else(|| "Nessuno stato ancora ricevuto dall'Admiralty.".to_owned(), |snap| inspect_ship(snap, ship_id),);
                let _ = writeln!(out, "{text}");
                let _ = out.flush();
            }
            //Ispezione dell'isola all'ultimo snapshot salvato
            UserCommand::InspectIsland(island_id) => {
                let text = self.latest_snapshot.as_ref().map_or_else(|| "Nessuno stato ancora ricevuto dall'Admiralty.".to_owned(),|snap| inspect_island(snap, island_id),);
                let _ = writeln!(out, "{text}");
                let _ = out.flush();
            }
            // Disegno della mappa rispetto l'ultimo snapshot
            UserCommand::Redraw => {
                let text = self.latest_snapshot.as_ref().map_or_else(|| "Nessuno stato ancora ricevuto dall'Admiralty.".to_owned(), render_snapshot,);
                let _ = writeln!(out, "{text}");
                let _ = out.flush();
            }
            UserCommand::Help => {
                let _ = writeln!(out, "Comandi Cartographer:\n  pause | resume | step | dump | redraw | quit\n  mode <seq|sim> | deadline <ms> | expire <ship_id>\n  ship <ship_id> | island <island_id>");
                let _ = out.flush();
            }
            // Dsiconnessione dello spettatore senza interrompere la partita
            UserCommand::Quit => {
                info!(target: "cartographer", "Uscita richiesta dall'utente (il gioco prosegue).");
                let _ = writeln!(out, "[Cartographer] Disconnessione volontaria. La partita prosegue senza osservatore.");
                let _ = out.flush();
                return false;
            }
        }
        true
    }

    // Invio comando all'Admiralty
    fn send_control<W: Write>(&self, ctrl: CartographerToAdmiralty, out: &mut W) {
        info!(target: "cartographer", "Invio comando all'Admiralty: {ctrl:?}");
        if let Err(err) = self.to_admiralty.send(ctrl) {
            warn!(target: "cartographer", "Impossibile inviare comando ({ctrl:?}): {err}");
            let _ = writeln!(out, "[Cartographer] Errore invio comando (Admiralty disconnessa).");
            let _ = out.flush();
        }
    }
}

// Avvio di un thread per leggere righe da stdin e invio sul canale non bloccante dal Cartographer
#[must_use]
pub fn spawn_stdin_reader(cmd_tx: Sender<UserCommand>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let stdin = io::stdin();
        for line_res in stdin.lock().lines() {
            match line_res {
                Ok(line) => match parse_user_command(&line) {
                    Ok(cmd) => {
                        let is_quit = cmd == UserCommand::Quit;
                        if cmd_tx.send(cmd).is_err() || is_quit {
                            break;
                        }
                    }
                    // tasto Invio a vuoto
                    Err(ParseCommandError::Empty) => {}
                    // Errore di sintassi
                    Err(err) => {
                        eprintln!("[Cartographer] {err}");
                    }
                },
                Err(err) => {
                    warn!(target: "cartographer", "Errore lettura stdin: {err}");
                    break;
                }
            }
        }
    })
}

// ============================================================================
// 5. SUITE DI TEST DETERMINISTICI
// ============================================================================

#[cfg(test)]
mod tests {
    use super::protocol::{Direction, ShipSpectatorInfo};
    use super::*;
    use crossbeam_channel::unbounded;

    fn sample_spectator_view() -> SpectatorView {
        let mut terrain = BTreeMap::new();
        for q in -2..=2 {
            let r1 = (-2_i32).max(-q - 2);
            let r2 = 2_i32.min(-q + 2);
            for r in r1..=r2 {
                terrain.insert(Cell::new(q, r), Terrain::Clear);
            }
        }
        terrain.insert(Cell::new(0, 0), Terrain::Island(IslandId(1)));
        terrain.insert(Cell::new(1, -1), Terrain::Rock);
        terrain.insert(Cell::new(-1, 1), Terrain::Cliff);

        let mut ships = BTreeMap::new();
        ships.insert(
            ShipId(0),
            ShipSpectatorInfo {
                id: ShipId(0),
                position: Cell::new(2, 0),
                hull: 3,
                max_hull: 3,
                afloat: true,
                moored_at: None,
                ally: Some(ShipId(1)),
                clues_held: Vec::new(),
                full_strength_clue_count: 0,
            },
        );

        let mut island_clues = BTreeMap::new();
        island_clues.insert(
            IslandId(1),
            protocol::Clue::Within {
                centre: Cell::new(0, 0),
                radius: 2,
            },
        );

        SpectatorView {
            archipelago_radius: 2,
            terrain,
            treasure: Cell::new(0, 2),
            wind: Direction::East,
            ships,
            island_clues,
            relayed_mail: Vec::new(),
        }
    }

    #[test]
    fn command_parser_handles_all_privileged_controls_and_rejects_bad_input() {
        assert_eq!(
            parse_user_command("pause"),
            Ok(UserCommand::Control(CartographerToAdmiralty::Pause))
        );
        assert_eq!(
            parse_user_command("STEP"),
            Ok(UserCommand::Control(CartographerToAdmiralty::Step))
        );
        assert_eq!(
            parse_user_command("mode sim"),
            Ok(UserCommand::Control(CartographerToAdmiralty::SetMode {
                mode: TurnMode::Simultaneous
            }))
        );
        assert_eq!(
            parse_user_command("deadline 250"),
            Ok(UserCommand::Control(CartographerToAdmiralty::SetDeadline {
                deadline_ms: 250
            }))
        );
        assert_eq!(
            parse_user_command("expire 3"),
            Ok(UserCommand::Control(CartographerToAdmiralty::ExpireTurn {
                ship: ShipId(3)
            }))
        );
        assert_eq!(
            parse_user_command("ship 2"),
            Ok(UserCommand::InspectShip(ShipId(2)))
        );
        assert!(parse_user_command("   ").is_err());
        assert!(parse_user_command("mode unknown").is_err());
        assert!(parse_user_command("deadline abc").is_err());
    }

    #[test]
    fn cartographer_receives_state_renders_and_forwards_commands() {
        let (adm_tx, adm_rx) = unbounded();
        let (ctrl_tx, ctrl_rx) = unbounded();
        let (user_tx, user_rx) = unbounded();

        let mut carto = Cartographer::new(
            adm_rx,
            ctrl_tx,
            user_rx,
            CartographerConfig {
                auto_render: true,
                start_paused: true,
            },
        );

        // Simula l'Admiralty che invia il primo stato completo e poi chiude il canale.
        adm_tx
            .send(AdmiraltyToCartographer::State {
                round: 1,
                state: sample_spectator_view(),
                events: vec![Event::Held { ship: ShipId(0) }],
                mode: TurnMode::Sequential,
            })
            .expect("send state");

        user_tx
            .send(UserCommand::Control(CartographerToAdmiralty::Step))
            .expect("send step");
        user_tx
            .send(UserCommand::InspectShip(ShipId(0)))
            .expect("send inspect");
        user_tx.send(UserCommand::Quit).expect("send quit");

        let mut output = Vec::new();
        carto.run(&mut output);

        let rendered = String::from_utf8(output).expect("valid utf8");
        assert!(rendered.contains("Round:   1"));
        assert!(rendered.contains("Mode: Sequential"));
        assert!(rendered.contains("X!"));
        assert!(rendered.contains("S0"));
        assert!(rendered.contains("Ispezione Ship 0"));

        // Verifica che l'Admiralty abbia ricevuto prima `Pause` (start_paused) e poi `Step`.
        assert_eq!(ctrl_rx.recv(), Ok(CartographerToAdmiralty::Pause));
        assert_eq!(ctrl_rx.recv(), Ok(CartographerToAdmiralty::Step));
    }
}
