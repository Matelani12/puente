//! Botones táctiles para las teclas de los mods. Hace una distribución aparte, «Puente», que se elige en
//! el menú táctil del propio juego: la del jugador no se toca, y volver a ella los quita.
use super::tactil::{self, BLANCO, GRIS, PIEDRA, ROJO, Tactil, VERDE, corta};
use super::tactil_puro::{Boton, cambiadas, distribucion, posibles};
use super::{puro, tr};
use crate::formas::{escribir_texto, leer_texto};
use mod_api::serde_json::{self, Value, json};
use mod_api::{ClientHost, DrawContext, PackType};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const FILA: f32 = 28.0;
/// Un mod con más teclas que estas empieza sin botones: llenaría la pantalla.
const MUCHAS: usize = 8;
const ID: &str = "puente";

static ABIERTA: AtomicBool = AtomicBool::new(false);
/// Vive fuera de la pantalla: girar el teléfono la hace de nuevo.
static PANEL: Mutex<Option<Panel>> = Mutex::new(None);

pub fn es_esta() -> bool {
    ABIERTA.load(Ordering::Relaxed)
}

pub fn abrir() {
    ABIERTA.store(true, Ordering::Relaxed);
}

pub fn cerrar() {
    ABIERTA.store(false, Ordering::Relaxed);
    *PANEL.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn con_panel<T>(host: &dyn ClientHost, zona: [f32; 4], hace: impl FnOnce(&mut Panel) -> T) -> T {
    let mut guardado = PANEL.lock().unwrap_or_else(|e| e.into_inner());
    let p = guardado.get_or_insert_with(|| Panel::nuevo(host));
    p.zona = zona;
    hace(p)
}

pub fn soltar(host: &mut dyn ClientHost) -> (bool, bool) {
    PANEL.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map_or((false, false), |p| p.soltar(host))
}

struct Tecla {
    boton: Boton,
    de: String,
    /// Cómo se llama la tecla que pulsa, o por qué no puede tener botón.
    cual: String,
    puede: bool,
    si: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Toque {
    Fila(usize),
    Todas,
    Guardar,
    Atras,
}

#[derive(Default)]
pub struct Panel {
    zona: [f32; 4],
    teclas: Vec<Tecla>,
    tactil: Tactil<Toque>,
    aviso: Option<(String, bool)>,
}

fn apuntes(host: &dyn ClientHost) -> PathBuf {
    host.config_dir().join("puente-tactil.json")
}

/// Todas las teclas de los demás mods. No hay lista pública: se prueban los nombres que salen en sus textos.
fn buscar(host: &dyn ClientHost) -> Vec<Tecla> {
    let mods = host.mods();
    let duenos: Vec<&str> = mods.ids().filter(|m| *m != "minecraft" && host.on(m)).collect();
    // `mod:tecla` → el texto con su nombre.
    let mut hay: BTreeMap<(String, String), Option<String>> = BTreeMap::new();
    let mut vistos = BTreeSet::new();
    for archivo in host.list_resources(PackType::ClientResources, "lang", "en_us.json") {
        if archivo.namespace() == "minecraft" {
            continue;
        }
        for bytes in host.resource_stack(PackType::ClientResources, &archivo) {
            let Ok(Value::Object(textos)) = serde_json::from_slice(&bytes) else { continue };
            for texto in textos.keys().filter(|t| vistos.insert((*t).clone())) {
                for id in posibles(texto) {
                    for m in &duenos {
                        if host.mod_key_mapping(m, &id).is_ok() {
                            hay.entry(((*m).to_owned(), id.clone())).or_insert_with(|| Some(texto.clone()));
                        }
                    }
                }
            }
        }
    }
    let guardadas = std::fs::read_to_string(host.instance_dir().join("sunrise-mods.txt")).unwrap_or_default();
    for (m, id) in cambiadas(&guardadas) {
        if duenos.contains(&m) && host.mod_key_mapping(m, id).is_ok() {
            hay.entry((m.to_owned(), id.to_owned())).or_insert(None);
        }
    }
    let mut cuantas: BTreeMap<String, usize> = BTreeMap::new();
    for (m, _) in hay.keys() {
        *cuantas.entry(m.clone()).or_default() += 1;
    }
    let elegidas = leer_apuntes(host);
    let mut teclas: Vec<Tecla> = hay
        .into_iter()
        .filter_map(|((m, id), texto)| {
            let tecla = host.mod_key_mapping(&m, &id).ok()?;
            let (clave, con) = tecla.binding(host).ok()?;
            let sin = clave.is_empty() || clave == "key.keyboard.unknown";
            // Un botón pulsa una sola tecla.
            let puede = !sin && con.bits == 0;
            let cual = match puede {
                true => tecla.translated_key_message(host).map_or_else(|_| clave.to_owned(), |t| host.text_string(&t)),
                false => tr(host, if sin { "puente.teclas.sin" } else { "puente.teclas.dos" }),
            };
            let nombre = texto.and_then(|t| host.translate(&t)).unwrap_or_else(|| id.replace('_', " "));
            let todo = format!("{m}:{id}");
            let si = puede && elegidas.get(&todo).copied().unwrap_or(cuantas[&m] <= MUCHAS);
            let de = mods.display_name(&m).unwrap_or(&m).to_owned();
            Some(Tecla { boton: Boton { id: todo, clave: clave.to_owned(), nombre }, de, cual, puede, si })
        })
        .collect();
    teclas.sort_by_key(|t| (cuantas[t.boton.id.split(':').next().unwrap_or_default()] > MUCHAS, t.de.to_lowercase(), t.boton.nombre.to_lowercase()));
    teclas
}

/// Lo elegido otra vez.
fn leer_apuntes(host: &dyn ClientHost) -> BTreeMap<String, bool> {
    let v: Value = std::fs::read_to_string(apuntes(host)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    serde_json::from_value(v["teclas"].clone()).unwrap_or_default()
}

/// Dice cuántas no cupieron.
fn guardar(host: &dyn ClientHost, teclas: &[Tecla]) -> Result<usize, String> {
    let casa = host.instance_dir();
    let activa = leer_texto(&casa.join("sunrise-touch.json"))?;
    let v: Value = activa.as_deref().map(serde_json::from_str).transpose().map_err(|e| e.to_string())?.unwrap_or_default();
    let carpeta = casa.join("controls").join(if v["control_style"] == "goy-control" { "goycontrol" } else { "mcpe" });
    let archivo = carpeta.join(format!("{ID}.json"));
    let mia = leer_texto(&archivo)?;
    let botones: Vec<Boton> = teclas.iter().filter(|t| t.si).map(|t| t.boton.clone()).collect();
    let mut sobran = 0;
    if !botones.is_empty() || mia.is_some() {
        // Con la mía puesta, la buena es la activa: ahí está lo último que movió.
        let base = if mia.is_some() && v["preset_id"] == ID { activa } else { mia.or(activa) };
        let base = base.map_or_else(|| leer_texto(&carpeta.join("default.json")), |t| Ok(Some(t)))?;
        let base = base.ok_or_else(|| tr(host, "puente.teclas.abre_antes"))?;
        let (texto, no_caben) = distribucion(&base, &botones, ID, &tr(host, "puente.teclas.explica"))?;
        escribir_texto(&archivo, &texto)?;
        sobran = no_caben;
    }
    let elegidas: BTreeMap<&str, bool> = teclas.iter().filter(|t| t.puede).map(|t| (t.boton.id.as_str(), t.si)).collect();
    escribir_texto(&apuntes(host), &json!({"teclas": elegidas}).to_string())?;
    Ok(sobran)
}

impl Panel {
    fn nuevo(host: &dyn ClientHost) -> Self {
        Self { teclas: buscar(host), ..Self::default() }
    }

    pub fn pintar(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        self.tactil.limpiar();
        tactil::cabecera(draw, &tr(host, "puente.teclas.titulo"), &tr(host, "puente.teclas.ayuda"), GRIS);
        let [x, y, w, h] = self.zona;
        let caja = [x, y, w, h - 52.0];
        draw.fill(caja, 0x9000_0000);
        let baja = self.tactil.lista(0, caja, self.teclas.len(), FILA);
        let (si, no) = (tr(host, "puente.menu.si"), tr(host, "puente.menu.no"));
        let (teclas, toques) = (&self.teclas, &mut self.tactil);
        let _ = draw.with_scissor(caja, &mut |draw| {
            for (i, t) in teclas.iter().enumerate() {
                let fy = y + i as f32 * FILA - baja;
                if fy + FILA < y || fy > y + caja[3] {
                    continue;
                }
                let corto = |t: &str| puro::que_quepa(t, w - 72.0, |t| draw.text_width(t));
                let (nombre, abajo) = (corto(&t.boton.nombre), corto(&format!("{} · {}", t.de, t.cual)));
                draw.text(&nombre, [x + 8.0, fy + 5.0], if t.si { BLANCO } else { 0xFF90_9090 }, true);
                draw.text(&abajo, [x + 8.0, fy + 16.0], GRIS, false);
                if t.puede {
                    let r = [x + w - 54.0, fy + 4.0, 46.0, 20.0];
                    tactil::boton(draw, r, if t.si { &si } else { &no }, if t.si { VERDE } else { ROJO }, mouse);
                    toques.toque(corta([x, fy, w, FILA], caja), Toque::Fila(i));
                }
                draw.fill([x + 4.0, fy + FILA - 1.0, w - 8.0, 1.0], 0x30FF_FFFF);
            }
        });
        self.tactil.barra(draw, 0);
        if self.teclas.is_empty() {
            tactil::centrado(draw, caja, &tr(host, "puente.teclas.ninguna"), y + 12.0, GRIS);
        }
        let pie = y + h - 20.0;
        if let Some((aviso, bien)) = &self.aviso {
            tactil::parrafo(draw, [x, pie - 28.0, w, 0.0], aviso, 2, if *bien { 0xFF80_E080 } else { 0xFFFF_9090 }, true);
        } else if !self.teclas.is_empty() {
            let cuantas = self.teclas.iter().filter(|t| t.si).count();
            tactil::parrafo(draw, [x, pie - 23.0, w, 0.0], &tr(host, "puente.teclas.cuantas").replace("%s", &cuantas.to_string()), 1, GRIS, true);
        }
        let tercio = (w - 12.0) / 3.0;
        let sitio = |i: f32| [x + i * (tercio + 6.0), pie, tercio, 20.0];
        if !self.teclas.is_empty() {
            let todas = if self.alguna() { "puente.teclas.quitar" } else { "puente.teclas.todas" };
            self.tactil.boton(draw, sitio(0.0), &tr(host, todas), PIEDRA, mouse, Toque::Todas);
            self.tactil.boton(draw, sitio(1.0), &tr(host, "puente.teclas.guardar"), VERDE, mouse, Toque::Guardar);
        }
        self.tactil.boton(draw, sitio(2.0), &tr(host, "gui.back"), PIEDRA, mouse, Toque::Atras);
    }

    fn alguna(&self) -> bool {
        self.teclas.iter().any(|t| t.si)
    }

    pub fn pulsar(&mut self, mouse: [f32; 2], button: i32) -> bool {
        self.tactil.pulsar(mouse, button)
    }

    pub fn arrastrar(&mut self, delta: [f32; 2]) -> bool {
        self.tactil.arrastrar(delta)
    }

    pub fn rueda(&mut self, mouse: [f32; 2], scroll: f64) -> bool {
        self.tactil.rueda(mouse, scroll)
    }

    /// Si el toque era de aquí, y si hay que volver a la lista.
    fn soltar(&mut self, host: &mut dyn ClientHost) -> (bool, bool) {
        let (mio, que) = self.tactil.soltar(host);
        if que.is_some() {
            self.aviso = None;
        }
        match que {
            Some(Toque::Fila(i)) => {
                if let Some(t) = self.teclas.get_mut(i) {
                    t.si = !t.si;
                }
            }
            Some(Toque::Todas) => {
                let si = !self.alguna();
                self.teclas.iter_mut().for_each(|t| t.si = si && t.puede);
            }
            Some(Toque::Guardar) => {
                self.aviso = Some(match guardar(host, &self.teclas) {
                    Ok(0) => (tr(host, if self.alguna() { "puente.teclas.listo" } else { "puente.teclas.quitados" }), true),
                    Ok(n) => (tr(host, "puente.teclas.sobran").replace("%s", &n.to_string()), true),
                    Err(e) => {
                        log::warn!("puente: botones táctiles: {e}");
                        (tr(host, "puente.teclas.mal").replace("%s", &e), false)
                    }
                });
            }
            Some(Toque::Atras) => return (mio, true),
            None => {}
        }
        (mio, false)
    }
}
