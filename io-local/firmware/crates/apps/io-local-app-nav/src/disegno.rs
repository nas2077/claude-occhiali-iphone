//! Come si disegna il navigatore.

use io_local_app_dashboard::{FIELD_NAV_MEZZO, FIELD_PLACE, MAX_ROUTE_POINTS, MapPoint, Pose, Voice, board};
use io_local_app_sdk::SystemSnapshot;
use io_local_ui::{MenuIcon, grande};
use io_local_ui::standby::{self, LIEVE, MEDIA, PICCOLA, PIENA, RIGHT, Segno};
use io_local_ui::stroke::Glyph;
use io_local_ui::{RectF, RenderBackend, StereoPainter, TextAlign, luma};

use crate::{Voce, posti};

/// Dove sta la mappa, e dove cominciano le parole alla sua destra.
const MAPPA: RectF = RectF::new(0.0, 0.0, 316.0, 220.0);
const PAROLE: f32 = 336.0;
/// Punti di lente per ogni passo di 5 metri, dalla più vicina.
const SCALE: [f32; crate::VICINANZE as usize] = [3.6, 2.2, 1.3, 0.8];
/// The most map points, roads and route together, drawn in one frame: the graphics chip takes a fixed list of commands
/// (12288 words) and a line costs about 45 words a point. Roads arrive biggest first, so the ones dropped are the smallest.
const PUNTI: usize = 170;

/// Le parole della strada, nell'ordine in cui il telefono le manda.
struct Strada<'a> {
    manca: &'a str,
    cosa: &'a str,
    totale: &'a str,
    poi: &'a str,
    meta: &'a str,
    svolta: &'a str,
}

impl<'a> Strada<'a> {
    fn leggi(testo: &'a str) -> Self {
        let mut parti = testo.split('\u{1f}');
        let mut parte = || parti.next().unwrap_or("");
        Self { manca: parte(), cosa: parte(), totale: parte(), poi: parte(), meta: parte(), svolta: parte() }
    }
}

pub(crate) fn mappa_e_svolta<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot, vicino: u8) {
    let testo = board().nav();
    if testo.is_empty() {
        let (parole, sotto) = if sys.ble_connected { ("Dove vuoi andare?", "Premi per scegliere") } else { ("Telefono non collegato", "La mappa arriva da lì") };
        let Some(pose) = board().pose().filter(|_| !board().roads().is_empty()) else {
            return standby::vuoto(painter, Segno::Menu(MenuIcon::Navigation), parole, sotto);
        };
        mappa(painter, pose, vicino);
        let dove = board().text(FIELD_PLACE).unwrap_or("");
        standby::riga(painter, if dove.is_empty() { "Sei qui" } else { dove }, PAROLE, 40.0, 18.0, RIGHT - PAROLE, PIENA, TextAlign::Left);
        standby::testo(painter, parole, RectF::from_min_max(PAROLE, 150.0, RIGHT, 180.0), PICCOLA, PICCOLA, MEDIA);
        standby::riga(painter, sotto, PAROLE, 204.0, PICCOLA - 2.0, RIGHT - PAROLE, LIEVE, TextAlign::Left);
        return;
    }
    mappa(painter, board().pose().unwrap_or(Pose { at: (128, 128), cos: 127, sin: 0 }), vicino);
    let strada = Strada::leggi(testo);
    let largo = RIGHT - PAROLE;
    svolta(painter, PAROLE + 20.0, 40.0, strada.svolta, 1.9);
    standby::riga(painter, strada.manca, PAROLE + 56.0, 52.0, 24.0, largo - 56.0, PIENA, TextAlign::Left);
    let cosa = if strada.cosa.is_empty() { strada.meta } else { strada.cosa };
    let (_, fine) = standby::testo(painter, cosa, RectF::from_min_max(PAROLE, 76.0, RIGHT, 142.0), 18.0, 14.0, PIENA);
    if !strada.poi.is_empty() && fine < 134.0 {
        let mut poi = heapless::String::<96>::new();
        for c in "Poi ".chars().chain(strada.poi.chars()) {
            let _ = poi.push(c);
        }
        // Una riga, o due se c'è posto.
        let righe = if fine < 110.0 { 2.0 } else { 1.0 };
        standby::testo(painter, &poi, RectF::new(PAROLE, fine + 10.0, largo, 14.0 + (righe - 1.0) * 14.0 * standby::RIGA + 0.5), 14.0, 14.0, LIEVE);
    }
    // Quando si arriva, e sopra quanto manca: il tempo e poi la strada, se ci stanno tutti e due.
    let mut pezzi = strada.totale.rsplit(" - ").filter(|pezzo| !pezzo.is_empty());
    standby::riga(painter, pezzi.next().unwrap_or(""), PAROLE, 206.0, PICCOLA - 1.0, largo, PIENA, TextAlign::Left);
    let mut x = PAROLE;
    for pezzo in pezzi.take(2) {
        if x > PAROLE && x + grande::larga(pezzo, grande::Cifre::Alte, PICCOLA - 1.0) > RIGHT {
            break;
        }
        x += standby::riga(painter, pezzo, x, 183.0, PICCOLA - 1.0, RIGHT - x, MEDIA, TextAlign::Left) + 14.0;
    }
}

/// Where a map point lands on the lens with the wearer at (`cx`, `cy`) facing up.
fn sulla_lente(punto: MapPoint, pose: Pose, scala: f32, cx: f32, cy: f32) -> (f32, f32) {
    let est = (f32::from(punto.0) - f32::from(pose.at.0)) * scala;
    let nord = (f32::from(punto.1) - f32::from(pose.at.1)) * scala;
    // The heading is a compass bearing, so "ahead" is (sin, cos) in east and north.
    let (cos, sin) = (f32::from(pose.cos) / 127.0, f32::from(pose.sin) / 127.0);
    (cx + est * cos - nord * sin, cy - est * sin - nord * cos)
}

/// Le vie attorno, con il davanti in alto e la strada da fare piena.
fn mappa<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, pose: Pose, vicino: u8) {
    let board = board();
    let scala = SCALE[usize::from(vicino).min(SCALE.len() - 1)];
    let (cx, cy) = (MAPPA.x + MAPPA.w * 0.5, MAPPA.y + MAPPA.h * 0.72);
    let route = board.route();
    painter.with_clip(MAPPA, |painter| {
        let mut linea = [(0.0f32, 0.0f32); MAX_ROUTE_POINTS];
        let mut disegnati = route.len();
        for road in board.roads() {
            let quanti = road.points.len();
            let mut si_vede = false;
            for (slot, punto) in linea.iter_mut().zip(road.points.iter()) {
                *slot = sulla_lente(*punto, pose, scala, cx, cy);
                si_vede |= MAPPA.contains(slot.0, slot.1);
            }
            // A road with no point on the panel is nearly always off it; skipping those keeps the drawing list short.
            if si_vede && quanti >= 2 && disegnati + quanti <= PUNTI {
                disegnati += quanti;
                let largo = match road.kind {
                    0 => 3.6,
                    1 => 2.8,
                    _ => 2.0,
                };
                painter.stroke_polyline(&linea[..quanti], largo, false, luma::SUBTLE, 255);
            }
        }
        for (slot, punto) in linea.iter_mut().zip(route.iter()) {
            *slot = sulla_lente(*punto, pose, scala, cx, cy);
        }
        if route.len() >= 2 {
            painter.stroke_polyline(&linea[..route.len()], 5.0, false, PIENA, 255);
        }
        painter.fill_circle(cx, cy, 13.0, 0, 255);
        painter.fill_poly(&[(cx, cy - 11.0), (cx - 8.0, cy + 8.0), (cx, cy + 4.0), (cx + 8.0, cy + 8.0)], PIENA, 255);
    });
}

/// La freccia della prossima svolta, larga una ventina di punti per `k`.
fn svolta<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, x: f32, y: f32, quale: &str, k: f32) {
    let mut linea = |punti: &[(f32, f32)]| {
        for coppia in punti.windows(2) {
            let (a, b) = (coppia[0], coppia[1]);
            painter.stroke_line(x + a.0 * k, y + a.1 * k, x + b.0 * k, y + b.1 * k, 2.0 * k, true, PIENA, 255);
        }
    };
    match quale {
        "left" | "right" => {
            let s = if quale == "left" { -1.0 } else { 1.0 };
            linea(&[(-6.0 * s, 11.0), (-6.0 * s, -4.0), (9.0 * s, -4.0)]);
            linea(&[(4.0 * s, -9.5), (9.5 * s, -4.0), (4.0 * s, 1.5)]);
        }
        "uturn" => {
            linea(&[(6.0, 11.0), (6.0, -7.0), (-6.0, -7.0), (-6.0, 7.0)]);
            linea(&[(-10.5, 2.0), (-6.0, 7.0), (-1.5, 2.0)]);
        }
        "arrive" => {
            painter.stroke_circle(x, y, 9.0 * k, 2.0 * k, PIENA, 255);
            painter.fill_circle(x, y, 3.5 * k, PIENA, 255);
        }
        "roundabout" => {
            linea(&[(0.0, -4.0), (0.0, -11.0)]);
            linea(&[(-4.0, -7.5), (0.0, -11.5), (4.0, -7.5)]);
            painter.stroke_circle(x, y + 3.0 * k, 6.5 * k, 2.0 * k, PIENA, 255);
        }
        _ => {
            linea(&[(0.0, 11.0), (0.0, -10.0)]);
            linea(&[(-6.0, -4.0), (0.0, -10.5), (6.0, -4.0)]);
        }
    }
}

/// Mentre si cerca un posto: chi ascolta, e le parole mentre si dicono.
pub(crate) fn ricerca<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot, voce: Voice, ascoltato: bool, parole: &str, stato: &str) {
    let (titolo, sotto) = match voce {
        _ if !sys.ble_connected => ("Telefono non collegato", ""),
        Voice::Listening => ("Dimmi dove", parole),
        _ if !stato.is_empty() && !stato.ends_with("...") => (stato, ""),
        _ if ascoltato => ("Cerco", parole),
        _ => ("Un attimo", ""),
    };
    let sotto = if sotto.is_empty() && voce == Voice::Listening { "Un indirizzo, un nome, «una farmacia»" } else { sotto };
    standby::vuoto(painter, Segno::Glifo(Glyph::Mic), titolo, sotto);
}

pub(crate) fn niente<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, cercato: &str) {
    standby::vuoto(painter, Segno::Menu(MenuIcon::Navigation), "Non ho trovato niente", cercato);
}

pub(crate) fn voce<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, d: f32, voce: Voce) {
    let (segno, parola, valore) = match voce {
        Voce::Fine => (Segno::Cerchio(true), "Fine del percorso", ""),
        Voce::Cerca => (Segno::Glifo(Glyph::Mic), "Cerca un posto", ""),
        Voce::Posto(quale) => {
            // «Farmacia Centrale, 120 m»: quanto è lontano va a destra.
            let posto = posti().1.nth(usize::from(quale)).unwrap_or("");
            let (nome, lontano) = posto.rsplit_once(", ").filter(|(_, fine)| fine.starts_with(|c: char| c.is_ascii_digit()) && fine.ends_with('m')).unwrap_or((posto, ""));
            (Segno::Menu(MenuIcon::Navigation), nome, lontano)
        }
        Voce::Mezzo => {
            let mezzo = match board().text(FIELD_NAV_MEZZO).unwrap_or("") {
                "piedi" => "a piedi",
                "auto" => "in auto",
                "bici" => "in bici",
                _ => "",
            };
            (Segno::Menu(MenuIcon::Motion), "Come ti muovi", mezzo)
        }
    };
    standby::voce(painter, d, segno, parola, valore);
}
