//! Un mod que no sabe nada del puente (CC0). Guarda en el jugador, de las dos formas de siempre, maná
//! (ficha con su tipo, sube solo) y cansancio (datos sueltos), y uno más que repone cada turno.
use mod_api::{AttachmentCodec, AttachmentDescriptor, AttachmentKey, Compound, Holder, Hooks, PlayerRef, RegistrationContext, Registrar, ServerHost, ServerTickEvent, ServerTickPhase, Tag};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Debug, Default)]
struct Mago {
    mana: i32,
}

static MAGO: OnceLock<AttachmentKey<Mago>> = OnceLock::new();
static TURNO: AtomicU32 = AtomicU32::new(0);

const CODEC: AttachmentCodec<Mago> = AttachmentCodec {
    encode: |m, _| Ok(Some(Compound::from([("mana".into(), Tag::Int(m.mana)), ("tope".into(), Tag::Int(200))]))),
    decode: |c, _| Ok(Mago { mana: match c.get(&"mana".into()) { Some(Tag::Int(n)) => *n, _ => 0 } }),
};

fn suelto(host: &mut dyn ServerHost, j: PlayerRef, clave: &str, n: Option<i32>) -> Option<i32> {
    match n {
        Some(n) => {
            if let Err(e) = j.set_persistent_data_key(host, &clave.into(), Some(&Tag::Int(n))) {
                log::warn!("suelta: {e:?}");
            }
            Some(n)
        }
        None => match j.persistent_data(host)?.get(&clave.into())? {
            Tag::Int(n) => Some(*n),
            _ => None,
        },
    }
}

#[derive(Default)]
struct Suelta;

#[mod_api::sunrise_mod]
impl Hooks for Suelta {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        match r.register_attachment_type(AttachmentDescriptor::new("prueba_suelta:mago", Mago::default).serialize(CODEC)) {
            Ok(k) => _ = MAGO.set(k),
            Err(e) => log::warn!("suelta: {e:?}"),
        }
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if !matches!(event.phase, ServerTickPhase::ServerTickStart { world_running: true }) {
            return;
        }
        let cada_segundo = TURNO.fetch_add(1, Ordering::Relaxed) % 20 == 0;
        for j in host.players().server_players() {
            if suelto(host, j, "Cansancio", None).is_none() {
                suelto(host, j, "Cansancio", Some(50));
            }
            suelto(host, j, "Terco", Some(9));
            let Some(k) = MAGO.get().filter(|_| cada_segundo) else { continue };
            let quien = Holder::Player(j.uuid());
            let mana = k.get(host, quien, |m| m.mana).unwrap_or(0);
            if let Err(e) = k.set(host, quien, Mago { mana: (mana + 1).min(200) }) {
                log::warn!("suelta: {e:?}");
            }
        }
    }
}
