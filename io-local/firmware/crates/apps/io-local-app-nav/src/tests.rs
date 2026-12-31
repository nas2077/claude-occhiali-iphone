//! Il navigatore con un telefono finto: la strada, la mappa, l'elenco, la ricerca a voce.

use super::*;
use io_local_app_dashboard::{FIELD_NAV, FIELD_NAV_MEZZO, FIELD_NAV_POSE, FIELD_NAV_ROAD, FIELD_NAV_ROUTE, FIELD_PLACE, FIELD_VOICE, reset, update};
use io_local_prove::{Foglio, Regole};
use std::format;
use std::string::String as Parole;
use std::sync::{Mutex, MutexGuard};
use std::vec::Vec as Lista;

static LAVAGNA: Mutex<()> = Mutex::new(());

struct Prova {
    app: NavApp,
    sys: SystemSnapshot,
    anim: DefaultAnimBank,
    cmds: ShellCmdQueue,
    _lavagna: MutexGuard<'static, ()>,
}

impl Prova {
    fn nuova() -> Self {
        let lavagna = LAVAGNA.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        let mut prova = Self { app: NavApp::new_standby(), sys: SystemSnapshot { ble_connected: true, ..Default::default() }, anim: DefaultAnimBank::new(), cmds: ShellCmdQueue::new(), _lavagna: lavagna };
        prova.app.on_enter(&prova.sys);
        prova
    }

    /// Passano `s` secondi; dà quello che si è detto al telefono: argomento e indice.
    fn passano(&mut self, s: f32) -> Lista<(u8, u8)> {
        let mut dette = self.dette();
        for _ in 0..(s * 60.0).ceil() as usize {
            self.app.tick(1.0 / 60.0, &self.sys, &mut self.anim, &mut self.cmds);
            dette.extend(self.dette());
        }
        dette
    }

    fn dette(&mut self) -> Lista<(u8, u8)> {
        let dette = self
            .cmds
            .iter()
            .filter_map(|cmd| match cmd {
                ShellCmd::SendDashboardAction(a) if a.kind == DashboardActionKind::Mappa => Some((a.arg, a.index)),
                ShellCmd::SendDashboardAction(a) if a.kind == DashboardActionKind::StopListening => Some((100, 0)),
                ShellCmd::SendDashboardAction(a) if a.kind == DashboardActionKind::DiscardDraft => Some((101, 0)),
                altro => panic!("{altro:?}"),
            })
            .collect();
        self.cmds.clear();
        dette
    }

    fn gira(&mut self, passi: i16) {
        self.app.on_input(AppInput::CrownRotate(passi), &self.sys, &mut self.anim, &mut self.cmds);
    }

    fn premi(&mut self) {
        self.app.on_input(AppInput::CrownPress, &self.sys, &mut self.anim, &mut self.cmds);
    }

    fn foglio(&mut self) -> Foglio {
        let (app, sys, anim) = (&mut self.app, &self.sys, &mut self.anim);
        Foglio::di(|p| app.render(p, sys, anim, &mut HitTable::new()))
    }
}

const REGOLE: Regole = Regole { alta: 26.0, bassa: 14.0, contorni: 0, segni_liberi: false };

fn feed(campo: u8, valore: &str) {
    update_feed(campo, valore.as_bytes());
}

/// Vie e strada, come le manda il telefono.
fn mappa(quante: usize, punti: usize) {
    let riga = |tipo: &str, n: usize, punti: usize| -> Parole {
        let mut testo = Parole::from(tipo);
        for p in 0..punti {
            testo.push_str(&format!("{:02x}{:02x}", 96 + (p * 64 / punti), 100 + (n * 7) % 60 + (p % 2) * 3));
        }
        testo
    };
    for n in 0..quante {
        update(FIELD_NAV_ROAD, n as u8, quante as u8, 1, riga(&format!("{}", n % 4), n, punti).as_bytes());
    }
    feed(FIELD_NAV_ROUTE, &riga("", 20, 24));
    feed(FIELD_NAV_POSE, "80807f00");
}

const STRADE: [&str; 5] = [
    "120 m\u{1f}Gira a destra in Via Padova\u{1f}2,4 km - 9 min - arrivo 16:42\u{1f}a sinistra in Via Arquà\u{1f}Casa\u{1f}right",
    "1,2 km\u{1f}Prosegui dritto su Viale Monza fino alla rotonda di Piazzale Loreto\u{1f}12,4 km - 1 h 19 min - arrivo 16:42\u{1f}alla rotonda prendi la terza uscita\u{1f}Aeroporto di Milano Linate, partenze\u{1f}straight",
    "\u{1f}\u{1f}\u{1f}\u{1f}Casa\u{1f}",
    "Arrivo\u{1f}\u{1f}\u{1f}\u{1f}Biblioteca comunale di Crescenzago\u{1f}arrive",
    "35 m\u{1f}Fai inversione\u{1f}800 m\u{1f}\u{1f}Casa\u{1f}uturn",
];

#[test]
fn con_una_strada_si_vede_la_svolta_quanto_manca_e_la_mappa() {
    let mut prova = Prova::nuova();
    mappa(8, 6);
    for (n, strada) in STRADE.iter().enumerate() {
        feed(FIELD_NAV, strada);
        for vicino in 0..VICINANZE {
            prova.app.vicino = vicino;
            prova.passano(0.1);
            prova.foglio().giusto(&format!("strada {n}, vicino {vicino}"), REGOLE);
        }
    }
    feed(FIELD_NAV, STRADE[0]);
    let foglio = prova.foglio();
    for parole in ["120 m", "arrivo 16:42", "9 min", "2,4 km", "Poi a sinistra in Via Arquà"] {
        assert!(foglio.trova(parole).is_some(), "manca {parole:?}: {:?}", foglio.testi());
    }
    assert!(foglio.ha("Gira a destra in Via Padova"));
    // Le parole stanno a destra della mappa, e la mappa non ci va sotto.
    assert!(foglio.scritte.iter().all(|s| s.x >= 336.0));
    assert!(foglio.tratti.iter().filter(|t| t.ritaglio.is_some()).all(|t| t.ritaglio.unwrap().x + t.ritaglio.unwrap().w <= 316.0));
    assert!(prova.app.stays_awake(), "in cammino resta accesa");
}

#[test]
fn senza_strada_dice_cosa_fare_con_o_senza_mappa_e_telefono() {
    let mut prova = Prova::nuova();
    let foglio = prova.foglio();
    foglio.giusto("vuoto", REGOLE);
    assert!(foglio.ha("Dove vuoi andare?") && !prova.app.stays_awake());
    mappa(8, 6);
    feed(FIELD_NAV_ROUTE, "");
    feed(FIELD_PLACE, "Sesto San Giovanni, Rondò, Metropolitana");
    let foglio = prova.foglio();
    foglio.giusto("solo mappa", REGOLE);
    assert!(foglio.ha("Dove vuoi andare?") && foglio.tratti.len() > 6);
    prova.sys.ble_connected = false;
    reset();
    assert!(prova.foglio().ha("Telefono non collegato"));
}

#[test]
fn finche_e_aperto_lo_ripete_al_telefono_e_ricollegandosi_subito() {
    let mut prova = Prova::nuova();
    assert_eq!(prova.passano(1.0), [(1, 0)]);
    assert_eq!(prova.passano(38.0), []);
    assert_eq!(prova.passano(42.0), [(1, 0), (1, 0)]);
    prova.sys.ble_connected = false;
    assert_eq!(prova.passano(50.0), []);
    prova.sys.ble_connected = true;
    assert_eq!(prova.passano(0.1), [(1, 0)]);
}

#[test]
fn la_rotella_avvicina_la_mappa_e_non_esce_dai_suoi_livelli() {
    let mut prova = Prova::nuova();
    mappa(1, 6);
    feed(FIELD_NAV, STRADE[0]);
    let largo = |prova: &mut Prova| {
        let strada = prova.foglio().tratti.iter().filter(|t| t.luce == 255 && t.cosa == "una linea" && t.punti > 4).map(|t| t.riquadro).next().unwrap();
        strada[2] - strada[0]
    };
    let mut prima = f32::MAX;
    prova.gira(-20);
    for _ in 0..VICINANZE {
        let ora = largo(&mut prova);
        assert!(ora < prima, "{ora} {prima}");
        prima = ora;
        prova.gira(1);
    }
    let ferma = largo(&mut prova);
    prova.gira(50);
    assert_eq!(largo(&mut prova), ferma);
}

#[test]
fn dall_elenco_si_sceglie_un_posto_il_mezzo_o_la_fine() {
    let mut prova = Prova::nuova();
    feed(FIELD_NAV_PLACES, "\u{1f}Casa, 120 m\u{1f}Lavoro, 4,2 km\u{1f}Palestra");
    feed(FIELD_NAV_MEZZO, "bici");
    prova.passano(0.1);
    prova.premi();
    prova.passano(0.5);
    let foglio = prova.foglio();
    foglio.giusto("elenco", REGOLE);
    for parole in ["Cerca un posto", "Casa", "120 m", "Lavoro", "4,2 km"] {
        assert!(foglio.trova(parole).is_some(), "manca {parole:?}: {:?}", foglio.testi());
    }
    prova.gira(2);
    assert!(prova.app.press_waits(&prova.sys), "un doppio clic è Claude, non un viaggio");
    prova.premi();
    assert_eq!(prova.passano(0.1), [(3, 1)]);
    assert_eq!(prova.app.pagina, Pagina::Mappa);
    // In viaggio la prima voce lo finisce.
    feed(FIELD_NAV, STRADE[0]);
    prova.premi();
    prova.passano(0.5);
    assert!(prova.foglio().ha("Fine del percorso"));
    prova.premi();
    assert_eq!(prova.passano(0.1), [(4, 0)]);
    // Il mezzo si cambia restando lì.
    prova.premi();
    prova.gira(20);
    prova.passano(1.0);
    assert!(prova.foglio().ha("in bici"));
    prova.premi();
    assert_eq!(prova.passano(0.1), [(2, 0)]);
    feed(FIELD_NAV_MEZZO, "piedi");
    assert!(prova.foglio().ha("a piedi"));
    prova.app.undo_press();
}

#[test]
fn si_cerca_un_posto_a_voce_e_si_sceglie_fra_quelli_trovati() {
    let mut prova = Prova::nuova();
    feed(FIELD_NAV_PLACES, "\u{1f}Casa, 120 m");
    prova.passano(0.1);
    prova.premi();
    prova.premi();
    assert_eq!(prova.passano(0.1), [(5, 0)]);
    assert!(prova.app.stays_awake());
    prova.foglio().giusto("un attimo", REGOLE);
    feed(FIELD_VOICE, "listening");
    prova.passano(0.5);
    let foglio = prova.foglio();
    foglio.giusto("ascolta", Regole { segni_liberi: true, ..REGOLE });
    feed(FIELD_DRAFT, "la farmacia più vicina aperta adesso, quella vicino alla metropolitana di Crescenzago");
    prova.passano(0.1);
    let foglio = prova.foglio();
    foglio.giusto("parole", Regole { segni_liberi: true, ..REGOLE });
    assert!(foglio.ha("la farmacia più vicina"), "{:?}", foglio.testi());
    feed(FIELD_VOICE, "");
    feed(FIELD_NAV_PLACES, "farmacia\u{1f}Farmacia Centrale, 350 m\u{1f}Farmacia Loreto, 1,1 km");
    prova.passano(0.5);
    let foglio = prova.foglio();
    foglio.giusto("trovati", REGOLE);
    assert!(foglio.trova("Farmacia Centrale").is_some() && foglio.trova("350 m").is_some());
    prova.gira(1);
    prova.premi();
    assert_eq!(prova.passano(0.1), [(3, 1)]);
}

#[test]
fn una_ricerca_a_vuoto_o_senza_risposta_torna_alla_mappa() {
    let mut prova = Prova::nuova();
    let cerca = |prova: &mut Prova| {
        prova.passano(0.1);
        prova.premi();
        prova.premi();
        prova.passano(0.1);
    };
    cerca(&mut prova);
    feed(FIELD_NAV_PLACES, "pizzeria sulla luna");
    prova.passano(0.1);
    let foglio = prova.foglio();
    foglio.giusto("niente", REGOLE);
    assert!(foglio.ha("pizzeria sulla luna"), "{:?}", foglio.testi());
    prova.premi();
    prova.passano(0.1);
    // Il telefono non risponde: dopo un po' si torna, e lui smette di ascoltare.
    prova.app.on_enter(&prova.sys);
    cerca(&mut prova);
    assert!(prova.passano(21.0).contains(&(101, 0)));
    assert_eq!(prova.app.pagina, Pagina::Mappa);
    // Un clic mentre ascolta: basta così.
    cerca(&mut prova);
    feed(FIELD_VOICE, "listening");
    prova.passano(0.1);
    prova.premi();
    assert_eq!(prova.passano(0.1), [(100, 0)]);
}

/// La mappa più fitta che il telefono può mandare resta un disegno breve.
#[test]
fn la_mappa_piu_fitta_non_costa_troppo() {
    let mut prova = Prova::nuova();
    mappa(60, 32);
    feed(FIELD_NAV, STRADE[1]);
    for vicino in 0..VICINANZE {
        prova.app.vicino = vicino;
        let foglio = prova.foglio();
        foglio.giusto("fitta", REGOLE);
        let punti: usize = foglio.tratti.iter().map(|t| t.punti).sum();
        assert!(punti < 260, "{punti} punti");
    }
}

#[test]
fn gesti_a_caso_e_dati_storti_non_rompono_niente() {
    let mut caso = 0x1234_5678u32;
    let mut prova = Prova::nuova();
    for n in 0..4_000 {
        caso = caso.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let k = (caso >> 16) as usize;
        match (caso >> 27) % 12 {
            0..=2 => prova.gira((k % 13) as i16 - 6),
            3 | 4 => prova.premi(),
            5 => feed(FIELD_NAV, if k % 3 == 0 { "" } else { STRADE[k % 5] }),
            6 => mappa(k % 9, 2 + k % 7),
            7 => feed(FIELD_NAV_PLACES, ["", "\u{1f}Casa, 120 m\u{1f}Lavoro", "bar", "bar\u{1f}Bar Sport, 40 m", "\u{1f}\u{1f}\u{1f}"][k % 5]),
            8 => feed(FIELD_VOICE, ["", "listening", "thinking"][k % 3]),
            9 => feed(FIELD_NAV_POSE, ["", "zz", "00ff8080", "ff00007f"][k % 4]),
            10 => prova.sys.ble_connected = k % 4 != 0,
            _ => prova.app.undo_press(),
        }
        prova.passano([0.02, 0.1, 0.5][k % 3]);
        prova.foglio().giusto(&format!("a caso {n}"), Regole { segni_liberi: true, ..REGOLE });
    }
}

#[test]
fn la_testa_non_gira_la_mappa() {
    let mut prova = Prova::nuova();
    mappa(8, 6);
    feed(FIELD_NAV, STRADE[0]);
    prova.passano(0.5);
    let prima = prova.foglio();
    for n in 0..60 {
        let input = AppInput::ImuMotion { yaw_deg: n as f32 * 3.0, pitch_deg: 20.0, roll_deg: 9.0, yaw_rate_dps: 180.0, pitch_rate_dps: 0.0, dt_s: 0.016 };
        prova.app.on_input(input, &prova.sys, &mut prova.anim, &mut prova.cmds);
    }
    prova.passano(0.5);
    let dopo = prova.foglio();
    assert!(dopo.scritte == prima.scritte && dopo.tratti == prima.tratti);
    assert!(!prova.app.capabilities().uses_imu_spatial);
}
