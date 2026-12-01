#![forbid(unsafe_code)]
//Impedisce a livello di compilatore qualsiasi blocco unsafe in tutto il crate, soddisfacendo il primo requisito assoluto di main.pdf
#![warn(clippy::pedantic)] // Attiva tutti i controlli di stile e correttezza "pedantic" di Clippy

use std::collections::{BTreeMap, BTreeSet};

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
3. ISOLA 1: Più posti ormeggio, Indebolimento Progressivo, Registro
============================================================================*/

/* 2 posti barca:
- Alla prima visita vende a basso prezzo (2 turni) una versione indebolita dell'indizio(se indebolibile; altrimenti chiede subito il prezzo pieno di 5 turni)
- Alla seconda visita vende l'indizio a piena potenza (5 turni) + il registro dei rivali
- Penalizza di +2 turni chi in precedenza ha abbandonato l'ormeggio prima della risposta
- Rifiuta l'ormeggio a chi ha già ottenuto l'indizio completo (`NothingMore`)*/
#[derive(Debug, Clone)]
pub struct Isola1 {
    true_clue: Clue,
    max_berths: usize,
    base_weak_wait: u32,
    base_full_wait: u32,
    weaken_step: u32,
    moored: BTreeSet<ShipId>,
    history: BTreeMap<ShipId, ShipHistory>,
    visitor_log: Vec<VisitorLogEntry>,
}

impl Isola1 {
    // Costruisce `Isola1` a partire dall'indizio vero fornito dal `Chart`
    #[must_use]
    pub const fn new(true_clue: Clue) -> Self {
        Self {
            true_clue,
            max_berths: 2,
            base_weak_wait: 2,
            base_full_wait: 5,
            weaken_step: 4,
            moored: BTreeSet::new(),
            history: BTreeMap::new(),
            visitor_log: Vec::new(),
        }
    }

    // Calcola quanti round deve attendere una specifica nave in base al suo storico
    fn required_wait_for(&self, h: &ShipHistory) -> u32 {
        // Penalità finita (max +4 turni) per chi è scappato in precedenza senza aspettare
        let desertion_penalty = h.early_departures.min(2).saturating_mul(2);
        let base = if h.received_weakened {
            self.base_full_wait
        } else {
            self.base_weak_wait
        };
        base.saturating_add(desertion_penalty)
    }
}

// Implementazione del trait `Island` per `Isola1`
impl Island for Isola1 {
    fn name(&self) -> &'static str {
        "Isola1"
    }

    // Restituisce il numero massimo di posti barca
    fn max_berths(&self) -> usize {
        self.max_berths
    }

    // Controlla se una nave può attraccare ora
    fn can_moor(&self, ship: ShipId) -> bool {
        if self.moored.contains(&ship) || self.moored.len() >= self.max_berths {
            return false;
        }
        !self.history.get(&ship).is_some_and(|h| h.received_full)
    }

    // Gestisce l'arrivo di una nave all'ormeggio
    fn on_moor(&mut self, ship: ShipId, round: u32) -> Result<(), MoorRejection> {
        if self.moored.contains(&ship) {
            return Err(MoorRejection::AlreadyMooredHere);
        }
        if self.history.get(&ship).is_some_and(|h| h.received_full)
        // Errore se la nave ha già l'indizio pieno
        {
            return Err(MoorRejection::AlreadyCompleted);
        }
        if self.moored.len() >= self.max_berths {
            // Errore se tutti gli ormeggi sono pieni
            return Err(MoorRejection::BerthsFull);
        }

        self.moored.insert(ship);
        let entry = self.history.entry(ship).or_default();
        entry.visits = entry.visits.saturating_add(1);
        entry.current_wait_rounds = 0;
        entry.current_moored_since = Some(round);
        entry.events.push(RecordedEvent::Moored { round });

        self.visitor_log.push(VisitorLogEntry {
            ship,
            moored_at_round: round,
            left_at_round: None,
        });
        Ok(())
    }

    fn on_leave(&mut self, ship: ShipId, round: u32) {
        if !self.moored.remove(&ship) {
            return;
        }

        if let Some(log) = self
            .visitor_log
            .iter_mut()
            .rev()
            .find(|e| e.ship == ship && e.left_at_round.is_none())
        {
            log.left_at_round = Some(round);
        }

        let required = self
            .history
            .get(&ship)
            .map_or(self.base_weak_wait, |h| self.required_wait_for(h));

        if let Some(entry) = self.history.get_mut(&ship) {
            // Se non ha ricevuto l'indizio completo ed è andato via prima della scadenza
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

    // Chiamato dal Chart a fine round per far avanzare il tempo di attesa
    fn on_round_tick(&mut self, _round: u32) -> Vec<IslandEffect> {
        for &ship in &self.moored {
            if let Some(entry) = self.history.get_mut(&ship) {
                entry.current_wait_rounds = entry.current_wait_rounds.saturating_add(1);
            }
        }
        Vec::new() //Vettore vuoto perchè non offre riparazioni
    }

    // Indica quanti turni mancano prima che l'isola risponda a `ship`
    fn remaining_wait(&self, ship: ShipId) -> Option<u32> {
        if !self.moored.contains(&ship) {
            return None;
        }
        let h = self.history.get(&ship)?;
        if h.received_full {
            return None;
        }
        let req = self.required_wait_for(h);
        Some(req.saturating_sub(h.current_wait_rounds))
    }

    fn ask_clue(&mut self, ship: ShipId, round: u32, sea_cells: &[Cell]) -> IslandResponse {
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

        /* Tempo maturato: decide se consegnare versione indebolita (prima vendita)
        oppure piena potenza (seconda vendita o indizio non indebolibile come Nearer)*/
        let give_weak = !h.received_weakened;
        let weak_attempt = if give_weak {
            self.true_clue.weaken(self.weaken_step, sea_cells)
        } else {
            None
        };

        // Prepara il registro dei rivali passati di qui
        let rival_sightings: Vec<VisitorLogEntry> = self
            .visitor_log
            .iter()
            .filter(|e| e.ship != ship)
            .cloned()
            .collect();

        let Some(entry) = self.history.get_mut(&ship) else {
            return IslandResponse::NothingMore;
        };

        if let Some(weak_clue) = weak_attempt {
            entry.received_weakened = true;
            // se la nave vuole la forma piena dovrà pagare il nuovo prezzo
            entry.current_wait_rounds = 0;
            entry.events.push(RecordedEvent::AskedClue {
                round,
                outcome: "weakened_clue",
            });
            IslandResponse::Clue {
                clue: weak_clue,
                rival_sightings: Vec::new(),
            }
        } else {
            entry.received_full = true;
            entry.events.push(RecordedEvent::AskedClue {
                round,
                outcome: "full_clue",
            });
            IslandResponse::Clue {
                clue: self.true_clue.clone(),
                rival_sightings,
            }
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
    fn mercantile_atoll_progressive_pricing_and_nothing_more() {
        let sea = sample_sea(6);
        let full_clue = Clue::Within {
            center: Cell::new(0, 0, 0),
            radius: 3,
        };
        let mut atoll = Isola1::new(full_clue.clone());
        let ship_a = ShipId(1);
        let ship_b = ShipId(2);

        // Ship B visita prima l'isola per popolare il registro
        assert!(atoll.on_moor(ship_b, 1).is_ok());
        atoll.on_leave(ship_b, 2);

        // Ship A ormeggia e chiede: deve attendere 2 turni per l'indizio indebolito
        assert!(atoll.on_moor(ship_a, 3).is_ok());
        assert_eq!(atoll.remaining_wait(ship_a), Some(2));
        assert_eq!(
            atoll.ask_clue(ship_a, 3, &sea),
            IslandResponse::Wait { remaining: 2 }
        );

        let _ = atoll.on_round_tick(4);
        let _ = atoll.on_round_tick(5);
        assert_eq!(atoll.remaining_wait(ship_a), Some(0));

        // Riceve la versione indebolita (raggio 3 + 4 = 7)
        match atoll.ask_clue(ship_a, 5, &sea) {
            IslandResponse::Clue { clue, .. } => {
                assert_eq!(
                    clue,
                    Clue::Within {
                        center: Cell::new(0, 0, 0),
                        radius: 7
                    }
                );
            }
            other => panic!("Expected weakened clue, got {other:?}"),
        }

        // Ora per la forma piena deve aspettare altri 5 turni
        assert_eq!(atoll.remaining_wait(ship_a), Some(5));
        for r in 6..=10 {
            let _ = atoll.on_round_tick(r);
        }

        // Riceve la forma piena + l'avvistamento di Ship B
        match atoll.ask_clue(ship_a, 10, &sea) {
            IslandResponse::Clue {
                clue,
                rival_sightings,
            } => {
                assert_eq!(clue, full_clue);
                assert_eq!(rival_sightings.len(), 1);
                assert_eq!(rival_sightings[0].ship, ship_b);
            }
            other => panic!("Expected full clue, got {other:?}"),
        }

        // Da questo momento ha NothingMore e non può ri-ormeggiare inutilmente
        assert_eq!(
            atoll.ask_clue(ship_a, 11, &sea),
            IslandResponse::NothingMore
        );
        atoll.on_leave(ship_a, 11);
        assert!(!atoll.can_moor(ship_a));
    }
}