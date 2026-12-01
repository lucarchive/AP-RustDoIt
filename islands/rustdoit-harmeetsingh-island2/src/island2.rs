#![forbid(unsafe_code)]
//Impedisce a livello di compilatore qualsiasi blocco unsafe in tutto il crate, soddisfacendo il primo requisito assoluto di main.pdf
#![warn(clippy::pedantic)] // Attiva tutti i controlli di stile e correttezza "pedantic" di Clippy

use std::collections::BTreeMap;

// ============================================================================
// 1. TIPI CONDIVISI / CONFINE CON IL PROTOCOLLO (da sostituire con Common_Code)
// ============================================================================

/// Identificativo univoco di una nave (ordinabile per determinismo)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShipId(pub u8);

/// Coordinata cubica esagonale (q + r + s == 0)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cell {
    pub q: i32,
    pub r: i32,
    pub s: i32,
}

impl Cell {
    /// Crea una nuova cella esagonale valida
    #[must_use]
    pub const fn new(q: i32, r: i32, s: i32) -> Self {
        Self { q, r, s }
    }

    /// Distanza esagonale tra due celle.
    #[must_use]
    pub const fn distance(self, other: Self) -> u32 {
        let dq = self.q.abs_diff(other.q);
        let dr = self.r.abs_diff(other.r);
        let ds = self.s.abs_diff(other.s);
        // Su griglia esagonale cubica la distanza è (|dq| + |dr| + |ds|) / 2
        (dq + dr + ds) / 2
    }

    /// Restituisce le 6 celle adiacenti
    #[must_use]
    pub const fn neighbors(self) -> [Self; 6] {
        [
            Self::new(self.q + 1, self.r - 1, self.s),
            Self::new(self.q + 1, self.r, self.s - 1),
            Self::new(self.q, self.r + 1, self.s - 1),
            Self::new(self.q - 1, self.r + 1, self.s),
            Self::new(self.q - 1, self.r, self.s + 1),
            Self::new(self.q, self.r - 1, self.s + 1),
        ]
    }
}

/// I tre assi della griglia esagonale
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HexAxis {
    Q,
    R,
    S,
}

/// Tipo di vincolo sul semipiano
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HalfPlaneBound {
    /// La coordinata sull'asse deve essere >= bound
    AtLeast(i32),
    /// La coordinata sull'asse deve essere <= bound
    AtMost(i32),
}

/// I 4 tipi di indizio previsti dal regolamento (main.pdf §3.4)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clue {
    Within {
        center: Cell,
        radius: u32,
    },
    Beyond {
        center: Cell,
        radius: u32,
    },
    HalfPlane {
        axis: HexAxis,
        bound: HalfPlaneBound,
    },
    Nearer {
        first: Cell,
        second: Cell,
    },
}

impl Clue {
    /// Valuta se una cella soddisfa il predicato dell'indizio
    #[must_use]
    pub const fn holds(&self, cell: Cell) -> bool {
        match *self {
            Self::Within { center, radius } => cell.distance(center) <= radius,
            Self::Beyond { center, radius } => cell.distance(center) > radius,
            Self::HalfPlane { axis, bound } => {
                let coord = match axis {
                    HexAxis::Q => cell.q,
                    HexAxis::R => cell.r,
                    HexAxis::S => cell.s,
                };
                match bound {
                    HalfPlaneBound::AtLeast(b) => coord >= b,
                    HalfPlaneBound::AtMost(b) => coord <= b,
                }
            }
            Self::Nearer { first, second } => cell.distance(first) < cell.distance(second),
        }
    }

    /*  Indebolisce l'indizio mantenendo lo stesso tipo e garantendo che ogni cella
    che soddisfa `self` soddisfi anche l'indizio restituito (main.pdf §4.2).
    Se non è possibile garantire l'inclusione (es. `Nearer`), restituisce `None`*/
    #[must_use]
    pub fn weaken(&self, step: u32, sea_cells: &[Cell]) -> Option<Self> {
        if step == 0 {
            return Some(self.clone());
        }
        match *self {
            Self::Within { center, radius } => Some(Self::Within {
                center,
                radius: radius.saturating_add(step),
            }),
            Self::Beyond { center, radius } => Some(Self::Beyond {
                center,
                radius: radius.saturating_sub(step),
            }),
            Self::HalfPlane { axis, bound } => {
                let delta = i32::try_from(step).unwrap_or(i32::MAX);
                let new_bound = match bound {
                    HalfPlaneBound::AtLeast(b) => HalfPlaneBound::AtLeast(b.saturating_sub(delta)),
                    HalfPlaneBound::AtMost(b) => HalfPlaneBound::AtMost(b.saturating_add(delta)),
                };
                Some(Self::HalfPlane {
                    axis,
                    bound: new_bound,
                })
            }
            Self::Nearer { first, second } => {
                /*  Sposta `second` più lontano da `first` e verifica esplicitamente che
                la nuova regione contenga interamente la vecchia su tutto il mare*/
                let current_dist = first.distance(second);
                let mut candidate_second = second;

                for _ in 0..step {
                    let best_next = candidate_second
                        .neighbors()
                        .into_iter()
                        .max_by_key(|&n| first.distance(n));
                    if let Some(next) = best_next
                        && first.distance(next) > first.distance(candidate_second)
                    {
                        candidate_second = next;
                    }
                }

                if first.distance(candidate_second) <= current_dist {
                    return None;
                }

                let weakened = Self::Nearer {
                    first,
                    second: candidate_second,
                };

                // Verifica formale richiesta da main.pdf §4.2
                let is_valid_superset = sea_cells
                    .iter()
                    .all(|&c| !self.holds(c) || weakened.holds(c));

                if is_valid_superset {
                    Some(weakened)
                } else {
                    None
                }
            }
        }
    }
}

// Errore restituito quando un ormeggio viene rifiutato
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoorRejection {
    BerthsFull,
    AlreadyMooredHere,
    AlreadyCompleted,
}

// Registro storico delle visite di altri giocatori che un'isola può condividere
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisitorLogEntry {
    pub ship: ShipId,
    pub moored_at_round: u32,
    pub left_at_round: Option<u32>,
}

// Risposta dell'isola a una richiesta `AskClue`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IslandResponse {
    // La nave deve attendere ancora `remaining` turni prima della consegna
    Wait {
        remaining: u32,
    },
    // L'isola consegna un indizio (a piena potenza o indebolito) ed eventuali info extra
    Clue {
        clue: Clue,
        rival_sightings: Vec<VisitorLogEntry>,
    },
    // L'isola non ha più nulla da offrire a questa nave (possiede già l'indizio pieno)
    NothingMore,
}

// Riparazione scafo
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandEffect {
    RepairHull { ship: ShipId, amount: u32 },
}

// Trait comune implementato da ogni isola chiamata dal CHART
pub trait Island {
    // Nome identificativo dell'isola
    fn name(&self) -> &'static str;

    // Numero massimo di posti barca contemporanei
    fn max_berths(&self) -> usize;

    // Indica se la nave può ormeggiare in questo momento
    fn can_moor(&self, ship: ShipId) -> bool;

    /// Registra l'ormeggio di una nave
    /// # Errors
    ///Restituisce `MoorRejection` se i posti sono pieni, la nave è già ormeggiata qui
    ///o ha già completato ogni transazione con l'isola
    fn on_moor(&mut self, ship: ShipId, round: u32) -> Result<(), MoorRejection>;

    // Registra la partenza (disormeggio) di una nave
    fn on_leave(&mut self, ship: ShipId, round: u32);

    /* Avanza di un round il tempo per tutte le navi attualmente ormeggiate
    e restituisce eventuali effetti di servizio (es. riparazioni)*/
    fn on_round_tick(&mut self, round: u32) -> Vec<IslandEffect>;

    /* Restituisce quanti turni deve ancora attendere la nave per ricevere risposta
    oppure `None` se la nave non è ormeggiata o ha già ottenuto l'indizio completo*/
    fn remaining_wait(&self, ship: ShipId) -> Option<u32>;

    // Gestisce l'azione `AskClue` di una nave ormeggiata
    fn ask_clue(&mut self, ship: ShipId, round: u32, sea_cells: &[Cell]) -> IslandResponse;
}

/*  ============================================================================
2. MEMORIA CONDIVISA DELLE VISITE PER SINGOLA NAVE
============================================================================*/

#[derive(Debug, Clone, PartialEq, Eq)]
enum RecordedEvent {
    Moored { round: u32 },
    AskedClue { round: u32, outcome: &'static str },
    Left { round: u32, early: bool },
}

// Stato memorizzato dall'isola per ciascuna nave che l'ha visitata
#[derive(Debug, Clone, Default)]
struct ShipHistory {
    // Numero totale di attracchi effettuati
    visits: u32,
    // Numero di volte in cui la nave è salpata prima di ricevere la risposta attesa
    early_departures: u32,
    // Turni di attesa accumulati nell'ormeggio corrente
    current_wait_rounds: u32,
    // Turno in cui è iniziato l'ormeggio corrente
    current_moored_since: Option<u32>,
    // Ha già ricevuto la versione indebolita dell'indizio
    received_weakened: bool,
    // Ha già ricevuto l'indizio a piena potenza
    received_full: bool,
    // Cronologia ordinata delle interazioni
    events: Vec<RecordedEvent>,
}

/* ============================================================================
3. ISOLA 2: 1 Posto, Mai Indebolito, Riparazione Scafo
============================================================================*/

/* 1 solo posto barca:
- Non indebolisce mai l'indizio: consegna sempre quello a piena potenza.
- Richiede un'attesa base di 4 turni (+3 per ogni fuga precedente, max +6).
- Durante l'attesa all'ormeggio ripara lo scafo della nave (+1 HP ogni 2 turni
completi di attesa, mai danneggiando la nave)*/
#[derive(Debug, Clone)]
pub struct Isola2 {
    true_clue: Clue,
    base_wait: u32,
    repair_interval_rounds: u32,
    moored: Option<ShipId>,
    history: BTreeMap<ShipId, ShipHistory>,
}

impl Isola2 {
    /// Costruisce `Isola2` a partire dall'indizio vero fornito dal `Chart`.
    #[must_use]
    pub const fn new(true_clue: Clue) -> Self {
        Self {
            true_clue,
            base_wait: 4,
            repair_interval_rounds: 2,
            moored: None,
            history: BTreeMap::new(),
        }
    }

    fn required_wait_for(&self, h: &ShipHistory) -> u32 {
        let penalty = h.early_departures.min(2).saturating_mul(3);
        self.base_wait.saturating_add(penalty)
    }
}

impl Island for Isola2 {
    fn name(&self) -> &'static str {
        "Isola2"
    }

    fn max_berths(&self) -> usize {
        1
    }

    fn can_moor(&self, ship: ShipId) -> bool {
        if self.moored.is_some() {
            return false;
        }
        !self.history.get(&ship).is_some_and(|h| h.received_full)
    }

    fn on_moor(&mut self, ship: ShipId, round: u32) -> Result<(), MoorRejection> {
        if self.moored == Some(ship) {
            return Err(MoorRejection::AlreadyMooredHere);
        }
        if self.history.get(&ship).is_some_and(|h| h.received_full) {
            return Err(MoorRejection::AlreadyCompleted);
        }
        if self.moored.is_some() {
            return Err(MoorRejection::BerthsFull);
        }

        self.moored = Some(ship);
        let entry = self.history.entry(ship).or_default();
        entry.visits = entry.visits.saturating_add(1);
        entry.current_wait_rounds = 0;
        entry.current_moored_since = Some(round);
        entry.events.push(RecordedEvent::Moored { round });
        Ok(())
    }

    fn on_leave(&mut self, ship: ShipId, round: u32) {
        if self.moored != Some(ship) {
            return;
        }
        self.moored = None;

        let required = self
            .history
            .get(&ship)
            .map_or(self.base_wait, |h| self.required_wait_for(h));

        if let Some(entry) = self.history.get_mut(&ship) {
            let left_early = !entry.received_full && entry.current_wait_rounds < required;
            if left_early {
                entry.early_departures = entry.early_departures.saturating_add(1);
            }
            entry.current_wait_rounds = 0;
            entry.current_moored_since = None;
            entry.events.push(RecordedEvent::Left {
                round,
                early: left_early,
            });
        }
    }

    fn on_round_tick(&mut self, _round: u32) -> Vec<IslandEffect> {
        let Some(ship) = self.moored else {
            return Vec::new();
        };

        let mut effects = Vec::new();
        if let Some(entry) = self.history.get_mut(&ship) {
            entry.current_wait_rounds = entry.current_wait_rounds.saturating_add(1);
            if self.repair_interval_rounds > 0
                && entry.current_wait_rounds % self.repair_interval_rounds == 0
            {
                // Il Chart applicherà +1 HP bloccandolo a `params.hull_strength`
                effects.push(IslandEffect::RepairHull { ship, amount: 1 });
            }
        }
        effects
    }

    fn remaining_wait(&self, ship: ShipId) -> Option<u32> {
        if self.moored != Some(ship) {
            return None;
        }
        let h = self.history.get(&ship)?;
        if h.received_full {
            return None;
        }
        let req = self.required_wait_for(h);
        Some(req.saturating_sub(h.current_wait_rounds))
    }

    fn ask_clue(&mut self, ship: ShipId, round: u32, _sea_cells: &[Cell]) -> IslandResponse {
        if self.moored != Some(ship) {
            return IslandResponse::NothingMore;
        }

        let Some(h) = self.history.get(&ship) else {
            return IslandResponse::NothingMore;
        };

        if h.received_full {
            if let Some(entry) = self.history.get_mut(&ship) {
                entry.events.push(RecordedEvent::AskedClue {
                    round,
                    outcome: "nothing_more",
                });
            }
            return IslandResponse::NothingMore;
        }

        let required = self.required_wait_for(h);
        if h.current_wait_rounds < required {
            let rem = required - h.current_wait_rounds;
            if let Some(entry) = self.history.get_mut(&ship) {
                entry.events.push(RecordedEvent::AskedClue {
                    round,
                    outcome: "wait",
                });
            }
            return IslandResponse::Wait { remaining: rem };
        }

        if let Some(entry) = self.history.get_mut(&ship) {
            entry.received_full = true;
            entry.events.push(RecordedEvent::AskedClue {
                round,
                outcome: "full_clue",
            });
        }

        IslandResponse::Clue {
            clue: self.true_clue.clone(),
            rival_sightings: Vec::new(),
        }
    }
}

// ============================================================================
// 4. SUITE DI TEST DETERMINISTICI (main.pdf §10.5)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_sea(radius: i32) -> Vec<Cell> {
        let mut cells = Vec::new();
        for q in -radius..=radius {
            let r1 = (-radius).max(-q - radius);
            let r2 = radius.min(-q + radius);
            for r in r1..=r2 {
                let s = -q - r;
                cells.push(Cell::new(q, r, s));
            }
        }
        cells
    }

    #[test]
    fn weakening_preserves_truth_and_superset_for_all_clue_kinds() {
        let sea = sample_sea(6);
        let treasure = Cell::new(1, -2, 1);

        let clues = [
            Clue::Within {
                center: Cell::new(0, 0, 0),
                radius: 2,
            },
            Clue::Beyond {
                center: Cell::new(-2, 2, 0),
                radius: 3,
            },
            Clue::HalfPlane {
                axis: HexAxis::Q,
                bound: HalfPlaneBound::AtLeast(1),
            },
            Clue::Nearer {
                first: Cell::new(2, -2, 0),
                second: Cell::new(-1, 1, 0),
            },
        ];

        for clue in &clues {
            assert!(clue.holds(treasure), "Base clue must hold for treasure");
            if let Some(weak) = clue.weaken(2, &sea) {
                assert!(weak.holds(treasure), "Weakened clue must hold for treasure");
                for &cell in &sea {
                    if clue.holds(cell) {
                        assert!(
                            weak.holds(cell),
                            "Weakened clue must be a superset of original clue"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn drydock_hermitage_berth_limit_desertion_penalty_and_repair() {
        let sea = sample_sea(6);
        let full_clue = Clue::Beyond {
            center: Cell::new(1, 0, -1),
            radius: 4,
        };
        let mut hermitage = Isola2::new(full_clue.clone());
        let ship_1 = ShipId(1);
        let ship_2 = ShipId(2);

        // Posto singolo: ship_1 occupa l'unico ormeggio
        assert!(hermitage.on_moor(ship_1, 1).is_ok());
        assert!(!hermitage.can_moor(ship_2));
        assert_eq!(hermitage.on_moor(ship_2, 1), Err(MoorRejection::BerthsFull));

        // ship_1 lascia presto (dopo 1 turno su 4): subisce penalità di +3 turni al ritorno
        let _ = hermitage.on_round_tick(2);
        hermitage.on_leave(ship_1, 2);

        assert!(hermitage.on_moor(ship_1, 5).is_ok());
        assert_eq!(hermitage.remaining_wait(ship_1), Some(7));

        // Attende tutti i 7 turni e riceve 3 riparazioni (+1 HP ai turni 2, 4, 6 di attesa)
        let mut repairs = 0;
        for r in 6..=12 {
            for eff in hermitage.on_round_tick(r) {
                let IslandEffect::RepairHull { ship, amount } = eff;
                assert_eq!(ship, ship_1);
                repairs += amount;
            }
        }
        assert_eq!(repairs, 3);

        // Ottiene direttamente l'indizio a piena potenza
        assert_eq!(
            hermitage.ask_clue(ship_1, 12, &sea),
            IslandResponse::Clue {
                clue: full_clue,
                rival_sightings: Vec::new(),
            }
        );
        assert_eq!(
            hermitage.ask_clue(ship_1, 13, &sea),
            IslandResponse::NothingMore
        );
    }
}