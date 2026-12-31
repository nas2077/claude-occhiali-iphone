//! Il suono dal microfono al telefono, tutto intero: l'anello in memoria, l'invio a pezzi, la conservazione sul chip e un
//! telefono che va e viene. Qualunque cosa faccia il collegamento, alla fine il telefono ha ogni blocco, uguale a com'era.
//!
//! Le regole di chi manda (`mic_live::push_step`), di chi conserva (`audio_store::spill`) e di chi riceve (`GlassesAudio`
//! nell'app) sono rifatte qui in piccolo; l'anello, chi taglia i pezzi e il registro sul chip sono quelli veri.

use std::collections::{BTreeMap, HashMap, VecDeque};

use io_local_hal::mic_stream::{self, BLOCK, FRAME, FRAME_MS, LIVE_FRAMES, PUSH_HEADER, PUSH_WINDOW, Pipeline, Pusher, Ring};
use io_local_storage::audio_log::{AudioChip, AudioLog, ChipFault, PAGE};

// Una prova sola per volta non ha interruzioni da fermare.
#[unsafe(no_mangle)]
extern "C" fn _critical_section_1_0_acquire() -> u32 {
    0
}

#[unsafe(no_mangle)]
extern "C" fn _critical_section_1_0_release(_: u32) {}

struct Caso(u64);

impl Caso {
    fn n(&mut self, sotto: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % u64::from(sotto)) as u32
    }
}

#[derive(Default)]
struct Chip {
    pages: HashMap<u32, Vec<u8>>,
    /// Quante scritture ogni mille non riescono.
    storto: u32,
    passi: u32,
}

impl AudioChip for Chip {
    fn erase(&mut self, block: u16) -> Result<(), ChipFault> {
        assert!((467..=995).contains(&block), "blocco {block}");
        (0..64).for_each(|page| drop(self.pages.remove(&(block as u32 * 64 + page))));
        Ok(())
    }

    fn program(&mut self, page: u32, data: &[u8; PAGE]) -> Result<(), ChipFault> {
        assert!(!self.pages.contains_key(&page), "scritta due volte");
        self.passi = self.passi.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let mut data = data.to_vec();
        if (self.passi >> 16) % 1_000 < self.storto {
            data[77] ^= 4;
        }
        self.pages.insert(page, data);
        Ok(())
    }

    fn read(&mut self, page: u32, col: u16, out: &mut [u8]) -> Result<bool, ChipFault> {
        match self.pages.get(&page) {
            Some(bytes) => out.copy_from_slice(&bytes[col as usize..col as usize + out.len()]),
            None => out.fill(0xFF),
        }
        Ok(false)
    }
}

/// Il telefono: mette insieme i pezzi, dice quello che ha, chiede quello che manca.
#[derive(Default)]
struct Telefono {
    ha: BTreeMap<u32, Vec<u8>>,
    mezzo: Option<(u32, usize, Vec<u8>)>,
    detti: u32,
    ultimo_pezzo: u32,
    chiede_da: u32,
}

impl Telefono {
    /// Torna il blocco che questo pezzo ha finito.
    fn pezzo(&mut self, ora: u32, pezzo: &[u8]) -> Option<u32> {
        self.ultimo_pezzo = ora;
        let (quale, seq) = (pezzo[0] as usize, u32::from_le_bytes(pezzo[1..5].try_into().unwrap()));
        let intero = u16::from_le_bytes([pezzo[5], pezzo[6]]) as usize;
        if quale == 0 {
            self.mezzo = Some((seq, intero, Vec::new()));
        }
        let Some((di, intero, byte)) = self.mezzo.as_mut().filter(|m| m.0 == seq) else { return None };
        byte.extend_from_slice(&pezzo[PUSH_HEADER..]);
        if byte.len() >= *intero {
            let (di, blocco) = (*di, mic_stream::unpack(byte).expect("un pezzo perso in mezzo a un blocco"));
            self.tieni(di, &blocco);
            self.mezzo = None;
            return Some(di);
        }
        None
    }

    fn tieni(&mut self, seq: u32, blocco: &[u8]) {
        assert_eq!(mic_stream::header(blocco).map(|h| h.seq), Some(seq));
        if let Some(prima) = self.ha.insert(seq, blocco.to_vec()) {
            assert_eq!(prima, blocco, "lo stesso numero è lo stesso suono");
        } else {
            self.detti += 1;
        }
    }

    /// Il primo che gli manca di quelli che gli occhiali hanno in memoria.
    fn fino_a(&self, da: u32) -> u32 {
        (da..).find(|n| !self.ha.contains_key(n)).unwrap()
    }
}

/// `minuti` di qualcuno che parla con un collegamento che fa quello che vuole; torna i blocchi fatti e quelli arrivati, e
/// quanti ne ha dovuti riscrivere l'anello.
fn giornata(seme: u64, minuti: u32, conserva: bool, fermo_massimo_s: u32) -> (Vec<Vec<u8>>, BTreeMap<u32, Vec<u8>>, u32) {
    let mut caso = Caso(seme.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut ring = Ring::new(Box::leak(vec![0u8; 316 * BLOCK].into_boxed_slice()), 0);
    let mut pipeline = Pipeline::new(9);
    let mut pusher = Pusher::new();
    let mut chip = Chip { storto: if seme % 3 == 0 { 20 } else { 0 }, passi: seme as u32, ..Chip::default() };
    let blocchi: Vec<u16> = (467..996).collect();
    let mut log = AudioLog::new(&blocchi);
    log.scan(&mut chip);
    let mut telefono = Telefono::default();
    let mut fatti: Vec<Vec<u8>> = Vec::new();
    let mut coda: VecDeque<Vec<u8>> = VecDeque::new();

    let (mut su, mut epoca, mut chiesto_su, mut fino) = (true, 1u32, 0u32, 0u32);
    let (mut spinge, mut letto, mut velocita, mut parla, mut cambia) = (false, 0u32, 8u32, true, 0u32);
    let fine = minuti * 60_000;
    // In fondo due minuti buoni, in silenzio: quello che manca arriva.
    for ora in (0..fine + 120_000).step_by(10) {
        let finale = ora >= fine;
        if ora >= fino && !finale {
            // Il collegamento cade o torna, a volte così in fretta che chi manda non se ne accorge.
            if su && caso.n(3) == 0 {
                su = false;
                fino = ora + if caso.n(3) == 0 { 10 } else { 1_000 + caso.n(fermo_massimo_s * 1_000) };
            } else {
                su = true;
                fino = ora + 2_000 + caso.n(40_000);
                velocita = [0, 1, 4, 12, 40][caso.n(5) as usize];
            }
            (epoca, chiesto_su, spinge) = (epoca + 1, ora + 200 + caso.n(1_500), spinge);
            coda.clear();
            telefono.mezzo = None;
        }
        if finale {
            if !su || velocita < 12 {
                (su, epoca, chiesto_su, velocita) = (true, epoca + 1, ora + 200, 40);
                coda.clear();
                telefono.mezzo = None;
            }
        }

        // Il microfono.
        if ora % FRAME_MS == 0 {
            if ora >= cambia {
                (parla, cambia) = (caso.n(4) > 0, ora + 500 + caso.n(9_000));
            }
            let forte = if parla && !finale { 300.0 } else { 0.0 };
            let mut frame: [i16; FRAME] = std::array::from_fn(|i| {
                let t = (ora as usize * 16 + i) as f64;
                (forte * (t * (0.05 + (ora / 100 % 17) as f64 * 0.01)).sin()) as i16 + caso.n(9) as i16 - 4
            });
            pipeline.limit((spinge && pusher.caught_up(&ring)).then_some(LIVE_FRAMES));
            for _ in 0..pipeline.push(&mut frame, ora, &mut ring) {
                let mut blocco = vec![0u8; BLOCK];
                ring.read(fatti.len() as u32, 0, &mut blocco);
                fatti.push(blocco);
            }
        }

        // Il telefono: chiede di essere servito, dice quello che ha, prende quello che era rimasto sul chip.
        if su && ora >= chiesto_su {
            let tace = ora.saturating_sub(telefono.ultimo_pezzo) >= 2_000 && ora >= telefono.chiede_da;
            if !spinge || telefono.detti >= 8 || tace {
                // Anche questo messaggio si può perdere.
                if caso.n(10) > 0 {
                    spinge = true;
                    ring.ack(telefono.fino_a(ring.tail()));
                    telefono.detti = 0;
                    letto = ora;
                }
                telefono.chiede_da = ora + 500;
            }
            if tace {
                // Un buco: lo chiede, a chi lo ha.
                let manca = telefono.fino_a(ring.tail());
                let mut blocco = vec![0u8; BLOCK];
                if ring.read(manca, 0, &mut blocco) == (manca, 0, BLOCK) {
                    telefono.tieni(manca, &blocco);
                }
            }
            if ora % 100 == 0
                && let Some(primo) = log.oldest()
            {
                let mut pagina = [0u8; PAGE];
                if log.read(&mut chip, primo, &mut pagina).is_ok()
                    && let Some(testa) = mic_stream::header(&pagina)
                {
                    telefono.tieni(testa.seq, &pagina);
                }
                let sotto = log.next(primo).unwrap_or(log.end());
                log.acknowledge(&mut chip, sotto);
            }
        } else if !su {
            // Chi era collegato prima non ha più chiesto niente.
            spinge = false;
        }

        // Chi manda: come `push_step`.
        if su && spinge {
            pusher.on_link(epoca);
            let mut pezzo = [0u8; 234];
            while coda.len() < 8 {
                let lungo = pusher.piece(&ring, &mut pezzo);
                if lungo == 0 {
                    break;
                }
                coda.push_back(pezzo[..lungo].to_vec());
                pusher.sent(&ring, lungo);
            }
            if ring.head() - ring.tail() < PUSH_WINDOW {
                letto = ora;
            }
        }
        // La radio: qualcuno non parte, e resta il primo della coda.
        for _ in 0..velocita {
            if !su || caso.n(20) == 0 {
                break;
            }
            let Some(pezzo) = coda.pop_front() else { break };
            if let Some(finito) = telefono.pezzo(ora, &pezzo) {
                // In ordine: prima di lui manca solo quello che sta già sul chip. Un buco qui è suono che arriverebbe dopo.
                let buco = (ring.tail()..finito).find(|n| !telefono.ha.contains_key(n));
                assert_eq!(buco, None, "seme {seme}: arriva {finito} e quello non ancora");
            }
        }

        // Chi conserva: come `spill`, un passo per volta e quando niente si muove.
        let pieno = (ring.head() - ring.tail()) * 2 > ring.capacity();
        if conserva && ora.saturating_sub(letto) >= 5_000 && (pieno || caso.n(3) == 0) {
            let numero = ring.tail();
            let mut blocco = [0u8; PAGE];
            if ring.read(numero, 0, &mut blocco).2 == BLOCK
                && let Ok(Some(_)) = log.append_numbered(&mut chip, numero, &blocco)
            {
                ring.ack(numero + 1);
            }
        }
    }
    (fatti, telefono.ha, ring.lost)
}

fn tutto(fatti: &[Vec<u8>], arrivati: &BTreeMap<u32, Vec<u8>>, seme: u64) {
    let mancano: Vec<u32> = (0..fatti.len() as u32).filter(|n| !arrivati.contains_key(n)).collect();
    assert!(mancano.is_empty(), "seme {seme}: di {} blocchi mancano {mancano:?}", fatti.len());
    assert_eq!(arrivati.len(), fatti.len(), "seme {seme}: mai uno in più");
    for (n, fatto) in fatti.iter().enumerate() {
        assert_eq!(&arrivati[&(n as u32)], fatto, "seme {seme}: il blocco {n} è cambiato per strada");
    }
}

#[test]
fn ogni_parola_arriva_una_volta_e_in_ordine_con_un_collegamento_lento_che_cade_e_torna() {
    for seme in 1..=12 {
        let (fatti, arrivati, persi) = giornata(seme, 6, true, 90);
        assert!(fatti.len() > 500, "seme {seme}: {} blocchi", fatti.len());
        assert_eq!(persi, 0, "seme {seme}: niente riscritto prima di essere al sicuro");
        tutto(&fatti, &arrivati, seme);
    }
}

#[test]
fn anche_senza_conservare_niente_bastano_i_settanta_secondi_della_memoria() {
    for seme in 20..=32 {
        let (fatti, arrivati, persi) = giornata(seme, 4, false, 8);
        if persi == 0 {
            tutto(&fatti, &arrivati, seme);
        }
        // Dove la memoria non è bastata manca solo quello che l'anello dice di aver riscritto.
        assert!(fatti.len() - arrivati.len() <= persi as usize, "seme {seme}: {} su {}, {persi} riscritti", arrivati.len(), fatti.len());
    }
}
