//! La pantalla de las mecánicas del jugador: lo que llevas, qué lo cambia, y hacer reglas nuevas
//! tocando (cuándo pasa, qué te quita, qué te da). Solo enseña lo que manda el servidor y le pide
//! cambios; no decide nada. No es un widget: vive dentro de la del menú.
use super::tactil::{BLANCO, GRIS, PIEDRA, ROJO, Tactil, VERDE, boton, cabecera, centrado, corta, dentro, en_su_idioma, nombre_en_el_juego, parrafo, titulo};
use super::{puro, tr};
use crate::formas::jugador::{ORDEN, Orden};
use crate::formas::puro::{AGACHADO, escribir_jugador, leer_regla};
use mod_api::{ClientHost, DrawContext};
use serde_json::{Value, json};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const FILA: f32 = 40.0;
const OPCION: f32 = 20.0;
const PIE: f32 = 26.0;
/// Lo que tarda en irse un aviso.
const AVISO: Duration = Duration::from_secs(8);
/// Lo más que se deja esperar entre una vez y otra.
const SEGUNDOS: i64 = 2000;
const AMARILLO: u32 = 0xFFE0_C060;

struct Abierta {
    vista: Value,
    pedida: Instant,
    aviso: Option<(String, Instant)>,
}

static ABIERTA: Mutex<Option<Abierta>> = Mutex::new(None);

fn abierta() -> MutexGuard<'static, Option<Abierta>> {
    ABIERTA.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn es_esta() -> bool {
    abierta().is_some()
}

pub fn cerrar() {
    *abierta() = None;
    *PANEL.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Lo que se está eligiendo. Vive fuera de la pantalla: girar el teléfono la hace de nuevo.
static PANEL: Mutex<Option<Panel>> = Mutex::new(None);

pub fn con_panel<T>(zona: [f32; 4], hace: impl FnOnce(&mut Panel) -> T) -> T {
    let mut guardado = PANEL.lock().unwrap_or_else(|e| e.into_inner());
    let p = guardado.get_or_insert_with(|| panel(zona));
    p.zona = zona;
    hace(p)
}

/// Desde el menú. `false` si el servidor no lleva un puente que lo entienda.
pub fn pedir_abrir(host: &mut dyn ClientHost) -> bool {
    pedir(host, json!({"op": "abre"}))
}

/// Llega del servidor: al pedirla, y como respuesta a cada petición.
pub fn llegar(host: &mut dyn ClientHost, texto: &str) {
    let Ok(mut vista) = serde_json::from_str::<Value>(texto) else { return };
    let abre = vista["abre"] == true;
    // Con otra delante no se abre encima.
    if (!abre && !es_esta()) || super::conversor::es_esta() || super::conectar::es_esta() {
        return;
    }
    {
        let mut a = abierta();
        let antes = a.as_ref().filter(|_| !abre).map(|a| a.vista["creada"].clone());
        let nuevo = vista["aviso"].as_str().filter(|t| !t.is_empty()).map(|t| (t.to_owned(), Instant::now()));
        let aviso = nuevo.or_else(|| a.take().filter(|_| !abre).and_then(|a| a.aviso));
        // La respuesta a «crea» no se pierde si llega otra vista antes de dibujar.
        if let Some(creada) = antes.filter(|_| vista["creada"].is_null()) {
            vista["creada"] = creada;
        }
        *a = Some(Abierta { vista, pedida: Instant::now(), aviso });
    }
    // Si ya está delante el menú del puente, él mismo la enseña.
    if abre && !host.mod_screen_open(super::YO) {
        cerrar();
    }
}

/// Una vez por segundo pide lo que hay ahora.
pub fn turno(host: &mut dyn ClientHost) {
    {
        let mut a = abierta();
        let Some(a) = a.as_mut().filter(|a| a.pedida.elapsed() >= Duration::from_secs(1)) else { return };
        a.pedida = Instant::now();
    }
    if host.mod_screen() == Some(super::YO) {
        pedir(host, json!({"op": "ver"}));
    } else {
        cerrar();
    }
}

fn pedir(host: &mut dyn ClientHost, orden: Value) -> bool {
    match ORDEN.get().map(|o| o.send(host, &Orden { texto: orden.to_string() })) {
        Some(Ok(_)) => true,
        otro => {
            log::warn!("puente: jugador: {otro:?}");
            false
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Toque {
    Hecho,
    Nueva,
    Volver,
    Interruptor(Value, bool),
    Quitar(Value),
    Paso(usize),
    /// En qué paso y qué; nada es «Nada» o «Siempre».
    Elegir(usize, Option<String>),
    Numero(bool),
    /// «o menos» ↔ «o más»
    MasMenos,
    Crear,
}

/// Los pasos de una regla nueva.
const CUANDO: usize = 0;
const GASTA: usize = 1;
const DA: usize = 2;
const SI: usize = 3;

#[derive(Default)]
pub struct Panel {
    zona: [f32; 4],
    nueva: bool,
    paso: usize,
    /// Lo elegido en cada paso y su número, como puesto en `puro::PASOS`.
    elegido: [Option<String>; 4],
    numero: [usize; 4],
    menos: bool,
    tactil: Tactil<Toque>,
    /// La regla cuyo «Quitar» ya se tocó una vez.
    segura: Option<Value>,
    creando: bool,
}

/// El puesto del número redondo más cercano por debajo.
fn puesto(n: i64) -> usize {
    puro::PASOS.iter().rposition(|p| *p <= n).unwrap_or(0)
}

fn panel(zona: [f32; 4]) -> Panel {
    Panel { zona, ..Panel::default() }
}

impl Panel {
    fn nueva(zona: [f32; 4]) -> Panel {
        let elegido = [Some("tiempo".to_owned()), None, None, None];
        Panel { zona, nueva: true, elegido, numero: [puesto(5), 0, 0, 0], menos: true, ..Panel::default() }
    }

    fn cuanto(&self, i: usize) -> i64 {
        puro::PASOS[self.numero[i]]
    }

    fn efecto(&self) -> bool {
        self.elegido[DA].as_deref().is_some_and(|d| d.starts_with("efecto:"))
    }

    /// Si el paso `i` lleva número con lo elegido.
    fn con_numero(&self, i: usize) -> bool {
        match self.elegido[i].as_deref() {
            Some(e) => i != CUANDO || ["tiempo", AGACHADO].contains(&e),
            None => false,
        }
    }

    fn elegida(&self) -> Value {
        let par = |i: usize| self.elegido[i].as_ref().map(|c| json!([c, self.cuanto(i)]));
        let si = self.elegido[SI].as_ref().map(|c| json!([c, self.menos, self.cuanto(SI)]));
        json!({"cuando": self.elegido[CUANDO], "cada": self.cuanto(CUANDO), "gasta": par(GASTA), "da": par(DA), "si": si})
    }

    fn reglas(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, v: &Value, mouse: [f32; 2]) {
        let [x, y, w, h] = self.zona;
        let edita = v["edita"] == true;
        let llevas: Vec<String> = v["cosas"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| format!("{}\u{a0}{}{}", titulo(host, &c[0]).replace(' ', "\u{a0}"), c[1], c[2].as_i64().map(|m| format!("/{m}")).unwrap_or_default()))
            .collect();
        parrafo(draw, [x + 4.0, y, w - 8.0, 0.0], &llevas.join("  ·  "), 2, 0xFF90_D0FF, false);
        let zona = [x, y + 22.0, w, h - PIE - 22.0];
        draw.fill(zona, 0x9000_0000);
        let reglas = v["reglas"].as_array().map(Vec::as_slice).unwrap_or_default();
        if let Some(e) = v["error"].as_str() {
            centrado(draw, zona, e, zona[1] + 16.0, 0xFFFF_9090);
        } else if reglas.is_empty() {
            centrado(draw, zona, &tr(host, "puente.jugador.nada"), zona[1] + 12.0, BLANCO);
            centrado(draw, zona, &tr(host, if edita { "puente.jugador.nada_crea" } else { "puente.jugador.nada_mira" }), zona[1] + 38.0, GRIS);
        }
        let baja = self.tactil.lista(0, zona, reglas.len(), FILA);
        let [si, no, quitar, seguro] = ["puente.menu.si", "puente.menu.no", "puente.conversor.quitar", "puente.conversor.seguro"].map(|c| tr(host, c));
        let falta = tr(host, "puente.jugador.falta");
        let (mut toques, segura) = (Vec::new(), &self.segura);
        let _ = draw.with_scissor(zona, &mut |draw| {
            for (i, r) in reglas.iter().enumerate() {
                let fy = zona[1] + i as f32 * FILA - baja;
                if fy + FILA < zona[1] || fy > zona[1] + zona[3] {
                    continue;
                }
                let esa = json!({"id": r["id"], "clave": r["clave"]});
                let puesta = r["si"] == true;
                let mut hasta = x + w - 8.0;
                if edita {
                    let b = [hasta - 44.0, fy + 10.0, 44.0, 20.0];
                    boton(draw, b, if puesta { &si } else { &no }, if puesta { VERDE } else { ROJO }, mouse);
                    toques.push((corta(b, zona), Toque::Interruptor(esa.clone(), !puesta)));
                    hasta = b[0] - 5.0;
                    if r["mia"] == true {
                        let ya = segura.as_ref() == Some(&esa);
                        let q = [hasta - 54.0, fy + 10.0, 54.0, 20.0];
                        boton(draw, q, if ya { &seguro } else { &quitar }, if ya { ROJO } else { PIEDRA }, mouse);
                        toques.push((corta(q, zona), Toque::Quitar(esa)));
                        hasta = q[0] - 5.0;
                    }
                }
                let texto = en_su_idioma(host, r["texto"].as_str().unwrap_or_default());
                let quien = r["falta"].as_str().filter(|f| !f.is_empty());
                let (texto, color) = match quien {
                    Some(f) => (format!("{} · {texto}", falta.replace("%s", f)), AMARILLO),
                    None => (texto, if puesta { BLANCO } else { 0xFF90_9090 }),
                };
                parrafo(draw, [x + 6.0, fy + 5.0, hasta - x - 8.0, 0.0], &texto, 3, color, false);
                draw.fill([x + 4.0, fy + FILA - 1.0, w - 8.0, 1.0], 0x30FF_FFFF);
            }
        });
        self.tactil.toques.extend(toques);
        self.tactil.barra(draw, 0);
        let (mitad, pie) = ((w - 6.0) / 2.0, y + h - 20.0);
        if edita {
            self.tactil.boton(draw, [x, pie, mitad, 20.0], &tr(host, "puente.jugador.nueva"), VERDE, mouse, Toque::Nueva);
        }
        let r = if edita { [x + mitad + 6.0, pie, mitad, 20.0] } else { [x + w / 4.0, pie, w / 2.0, 20.0] };
        self.tactil.boton(draw, r, &tr(host, "gui.done"), PIEDRA, mouse, Toque::Hecho);
    }

    /// Lo que se puede elegir en este paso: qué es, cómo se llama y lo que se ve a la derecha.
    fn opciones(&self, host: &dyn ClientHost, v: &Value) -> Vec<(Option<String>, String, String)> {
        let lista = |c: &str| v[c].as_array().map(Vec::as_slice).unwrap_or_default();
        // No se cambia una cosa por ella misma.
        let otra = if self.paso == DA { &self.elegido[GASTA] } else if self.paso == GASTA { &self.elegido[DA] } else { &None };
        let cosas = lista("cosas").iter().filter(|c| c[0][0].as_str() != otra.as_deref()).map(|c| {
            let hay = c[2].as_i64().map_or_else(|| c[1].to_string(), |m| format!("{}/{m}", c[1]));
            (c[0][0].as_str().map(str::to_owned), titulo(host, &c[0]), hay)
        });
        let nada = |clave: &str| vec![(None, tr(host, clave), String::new())];
        let par = |c: &Value| (c[0].as_str().map(str::to_owned), titulo(host, c));
        match self.paso {
            CUANDO => {
                let fijas = [("tiempo", "puente.jugador.tiempo"), (AGACHADO, "puente.jugador.agachado")];
                let fijas = fijas.map(|(id, clave)| (Some(id.to_owned()), tr(host, clave), String::new()));
                fijas.into_iter().chain(lista("sucesos").iter().map(|s| (par(s).0, par(s).1, String::new()))).collect()
            }
            GASTA => nada("puente.jugador.nada_elegido").into_iter().chain(cosas).collect(),
            DA => {
                let efecto = tr(host, "puente.jugador.efecto");
                let efectos = lista("efectos").iter().map(|e| (par(e).0, par(e).1, efecto.clone()));
                nada("puente.jugador.nada_elegido").into_iter().chain(cosas).chain(efectos).collect()
            }
            _ => nada("puente.jugador.siempre").into_iter().chain(cosas).collect(),
        }
    }

    /// La regla elegida, dicha con palabras.
    fn frase(&self, host: &dyn ClientHost, v: &Value) -> Option<String> {
        let regla = leer_regla(&escribir_jugador(&self.elegida()).ok()?).ok()?;
        let nombre = |clase: &str, id: &str| {
            let hay = |c: &&Value| c[0].as_str() == Some(id);
            let en = |lista: &str| v[lista].as_array().map(Vec::as_slice).unwrap_or_default();
            match clase {
                "efecto" => nombre_en_el_juego(host, clase, id),
                _ => en("cosas").iter().map(|c| &c[0]).chain(en("sucesos")).find(hay).map(|c| titulo(host, c)),
            }
            .unwrap_or_else(|| id.to_owned())
        };
        Some(regla.explicar_con(v["en"] == true, &nombre))
    }

    fn eligiendo(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, v: &Value, mouse: [f32; 2]) {
        let [x, y, w, h] = self.zona;
        // Los cuatro pasos, siempre a la vista: se puede volver a cualquiera.
        let ancho = (w - 9.0) / 4.0;
        for (i, clave) in ["puente.jugador.cuando", "puente.jugador.quita", "puente.jugador.da", "puente.jugador.si"].into_iter().enumerate() {
            let r = [x + i as f32 * (ancho + 3.0), y, ancho, 18.0];
            let fondo = if i == self.paso { 0xFF35_60A0 } else if self.elegido[i].is_some() { 0xFF2A_4030 } else { 0xFF30_3034 };
            self.tactil.boton(draw, r, &tr(host, clave), fondo, mouse, Toque::Paso(i));
        }
        let pie = y + h - 20.0;
        let numeros = pie - 46.0;
        let zona = [x, y + 21.0, w, numeros - y - 24.0];
        draw.fill(zona, 0x9000_0000);
        let opciones = self.opciones(host, v);
        let baja = self.tactil.lista(0, zona, opciones.len(), OPCION);
        let (mut toques, paso, elegida) = (Vec::new(), self.paso, &self.elegido[self.paso]);
        let _ = draw.with_scissor(zona, &mut |draw| {
            for (n, (id, nombre, derecha)) in opciones.iter().enumerate() {
                let fila = [x, zona[1] + n as f32 * OPCION - baja, w, OPCION - 1.0];
                if fila[1] + OPCION < zona[1] || fila[1] > zona[1] + zona[3] {
                    continue;
                }
                if elegida == id {
                    draw.fill(fila, VERDE);
                } else if dentro(fila, mouse) && dentro(zona, mouse) {
                    draw.fill(fila, 0x30FF_FFFF);
                }
                let dx = x + w - 8.0 - draw.text_width(derecha);
                let t = puro::que_quepa(nombre, dx - x - 12.0, |t| draw.text_width(t));
                draw.text(&t, [x + 6.0, fila[1] + 6.0], BLANCO, true);
                draw.text(derecha, [dx, fila[1] + 6.0], GRIS, false);
                toques.push((corta(fila, zona), Toque::Elegir(paso, id.clone())));
            }
        });
        self.tactil.toques.extend(toques);
        self.tactil.barra(draw, 0);
        // − número +
        if self.con_numero(paso) {
            let n = self.cuanto(paso).to_string();
            let clave = match paso {
                CUANDO => "puente.jugador.cada",
                DA if self.efecto() => "puente.jugador.segundos",
                SI if self.menos => "puente.jugador.menos",
                SI => "puente.jugador.mas",
                _ => "",
            };
            let dice = if clave.is_empty() { n } else { tr(host, clave).replace("%s", &n) };
            let medio = [x + 43.0, numeros, w - 86.0, 20.0];
            if paso == SI {
                self.tactil.boton(draw, medio, &dice, PIEDRA, mouse, Toque::MasMenos);
            } else {
                draw.fill([x, numeros, w, 20.0], 0xC000_0000);
                draw.text(&dice, [x + (w - draw.text_width(&dice)) / 2.0, numeros + 6.0], BLANCO, true);
            }
            self.tactil.boton(draw, [x, numeros, 40.0, 20.0], "−", PIEDRA, mouse, Toque::Numero(false));
            self.tactil.boton(draw, [x + w - 40.0, numeros, 40.0, 20.0], "+", PIEDRA, mouse, Toque::Numero(true));
        }
        let frase = self.frase(host, v);
        let listo = frase.is_some();
        let dice = frase.unwrap_or_else(|| tr(host, "puente.jugador.elige"));
        parrafo(draw, [x, numeros + 23.0, w, 0.0], &dice, 2, if listo { 0xFF80_E080 } else { GRIS }, true);
        let mitad = (w - 6.0) / 2.0;
        let primero = [x, pie, mitad, 20.0];
        if paso < DA {
            self.tactil.boton(draw, primero, &tr(host, "puente.jugador.siguiente"), VERDE, mouse, Toque::Paso(paso + 1));
        } else if listo {
            self.tactil.boton(draw, primero, &tr(host, "puente.conversor.crear"), VERDE, mouse, Toque::Crear);
        } else {
            boton(draw, primero, &tr(host, "puente.conversor.crear"), 0xFF30_3034, mouse);
        }
        self.tactil.boton(draw, [x + mitad + 6.0, pie, mitad, 20.0], &tr(host, "gui.back"), PIEDRA, mouse, Toque::Volver);
    }

    /// `true` si hay que cerrar la pantalla.
    fn hacer(&mut self, host: &mut dyn ClientHost, que: Toque) -> bool {
        let segura = self.segura.take();
        let con = |op: &str, mut esa: Value| {
            esa["op"] = json!(op);
            esa
        };
        match que {
            Toque::Hecho => return true,
            Toque::Nueva => *self = Panel::nueva(self.zona),
            Toque::Volver => *self = panel(self.zona),
            Toque::Interruptor(esa, si) => {
                let mut orden = con("pon", esa);
                orden["si"] = json!(si);
                pedir(host, orden);
            }
            // Se borra para todos: hay que tocar dos veces.
            Toque::Quitar(esa) if segura.as_ref() == Some(&esa) => _ = pedir(host, con("quita", esa)),
            Toque::Quitar(esa) => self.segura = Some(esa),
            Toque::Paso(i) => {
                self.paso = i;
                self.tactil.bajas = [0.0; 2];
            }
            Toque::Elegir(i, id) => {
                if self.elegido[i] != id {
                    // Un comienzo razonable: la mitad de lo que cabe, o 10 segundos de efecto.
                    let max = abierta().as_ref().and_then(|a| {
                        a.vista["cosas"].as_array()?.iter().find(|c| id.is_some() && c[0][0].as_str() == id.as_deref())?[2].as_i64()
                    });
                    self.elegido[i] = id;
                    match i {
                        SI => self.numero[SI] = puesto(max.map_or(10, |m| m / 2)),
                        DA => self.numero[DA] = if self.efecto() { puesto(10) } else { 0 },
                        GASTA => self.numero[GASTA] = 0,
                        _ => {}
                    }
                }
            }
            Toque::Numero(sube) => {
                let tiempo = self.paso == CUANDO || (self.paso == DA && self.efecto());
                let tope = if tiempo { puesto(SEGUNDOS) } else { puro::PASOS.len() - 1 };
                let n = &mut self.numero[self.paso];
                *n = if sube { (*n + 1).min(tope) } else { n.saturating_sub(1) };
            }
            Toque::MasMenos => self.menos = !self.menos,
            Toque::Crear => {
                self.creando = true;
                // La respuesta del intento anterior no vale para este.
                if let Some(a) = abierta().as_mut() {
                    a.vista["creada"] = Value::Null;
                }
                pedir(host, json!({"op": "crea", "regla": self.elegida()}));
            }
        }
        false
    }

    pub fn pintar(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        let Some((v, aviso)) = abierta().as_ref().map(|a| {
            let aviso = a.aviso.as_ref().filter(|(_, desde)| desde.elapsed() < AVISO).map(|(t, _)| t.clone());
            (a.vista.clone(), aviso)
        }) else {
            return;
        };
        // Creada: se vuelve a la lista, donde ya sale. Con un fallo se queda para corregirlo.
        if self.creando && v["creada"].is_boolean() {
            self.creando = false;
            if v["creada"] == true {
                *self = panel(self.zona);
            }
        }
        self.tactil.limpiar();
        let arriba = tr(host, if self.nueva { "puente.jugador.nueva" } else { "puente.jugador.titulo" });
        let (abajo, color) = aviso.map_or_else(|| (tr(host, "puente.jugador.ayuda"), GRIS), |t| (t, 0xFFFF_E080));
        cabecera(draw, &arriba, &abajo, color);
        if self.nueva { self.eligiendo(host, draw, &v, mouse) } else { self.reglas(host, draw, &v, mouse) }
    }

    pub fn pulsar(&mut self, mouse: [f32; 2], button: i32) -> bool {
        self.tactil.pulsar(mouse, button)
    }

    pub fn arrastrar(&mut self, delta: [f32; 2]) -> bool {
        self.tactil.arrastrar(delta)
    }

    /// Si era suyo, y si hay que cerrar.
    pub fn soltar(&mut self, host: &mut dyn ClientHost) -> (bool, bool) {
        let (mio, que) = self.tactil.soltar(host);
        (mio, que.is_some_and(|que| self.hacer(host, que)))
    }

    pub fn rueda(&mut self, mouse: [f32; 2], scroll: f64) -> bool {
        self.tactil.rueda(mouse, scroll)
    }
}
