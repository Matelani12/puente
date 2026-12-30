//! Las conexiones entre mecánicas, en JEI: qué hace cada regla y cuánto vale cada objeto.
//! Las sabe el servidor, así que las manda a cada jugador justo antes que las recetas, que es
//! cuando JEI lo lee todo. No nombra ninguna mecánica: los nombres los ponen los mods.
use super::textos::{Llegado, con_nombres, trocear};
use super::*;
use mod_api::{PayloadId, PlayerRef, ServerHost, ToClient, Wire};
use std::sync::Mutex;

const CANAL: &str = "puente:conexiones";
/// Textos por mensaje: unos 800 kB, y el juego admite 1 MB. Va junto a propósito, porque JEI lee
/// una sola vez al entrar y con varios mensajes leería a medias.
const POR_MENSAJE: usize = 200;
const TIPO: &str = "puente:conexiones";
const ESTACION: &str = "puente:conversor";
const TAMANO: [i32; 2] = [150, 74];
const LINEA: i32 = 10;

#[derive(Clone, Debug, PartialEq, Eq, Wire)]
pub struct Trozo {
    pub primero: bool,
    pub ultimo: bool,
    pub textos: Vec<String>,
}

static ENVIO: OnceLock<ToClient<Trozo>> = OnceLock::new();
static LLEGADO: Mutex<Llegado> = Mutex::new(Llegado::nuevo());

pub fn registrar(r: &mut dyn Registrar) {
    let mut canales = r.payload_handlers();
    // Opcional: quien no tenga el puente entra igual.
    let envio = canales.registrar("2").optional().play_to_client_typed::<Trozo>(PayloadId(CANAL.to_owned()), |trozo, _| {
        LLEGADO.lock().unwrap_or_else(|e| e.into_inner()).llegar(trozo.primero, trozo.ultimo, &trozo.textos);
        Ok(())
    });
    let _ = ENVIO.set(envio);
}

pub fn enviar(host: &mut dyn ServerHost, jugador: PlayerRef) {
    let Some(envio) = ENVIO.get() else { return };
    let texto = match crate::formas::para_pantalla(host, crate::idioma::de_jugador(jugador.uuid())) {
        Ok(t) => t,
        Err(e) => {
            log::warn!("puente: conexiones sin enviar a la pantalla: {e}");
            return;
        }
    };
    let textos = trocear(&texto);
    let mensajes = textos.chunks(POR_MENSAJE);
    let cuantos = mensajes.len();
    for (i, textos) in mensajes.enumerate() {
        let textos = textos.iter().map(|t| (*t).to_owned()).collect();
        let trozo = Trozo { primero: i == 0, ultimo: i + 1 == cuantos, textos };
        if let Err(e) = envio.send(host, jugador, &trozo) {
            // Al entrar aún no se le puede mandar nada y se repite luego; lo demás es un fallo.
            if matches!(e, mod_api::PayloadSendError::EncodeFailed(_)) {
                log::warn!("puente: conexiones sin enviar: {e:?}");
            }
            return;
        }
    }
}

/// Un hueco con lo que nombra el servidor; nada si aquí no existe.
fn hueco(host: &dyn ClientHost, v: &Value) -> Option<Vec<Ingrediente>> {
    let id = v[1].as_str()?.to_owned();
    let fluido = v[0] == "fluido";
    let cantidad = v[2].as_i64()?.clamp(1, if fluido { 1_000_000 } else { 99 }) as u32;
    let cosa = if fluido { Cosa::Fluido(id) } else { Cosa::Item(id) };
    resolver(host, &Parte { cosa, cantidad, probabilidad: None }).ok()
}

/// Cambia cada «⟦clase:mod:id⟧» por su nombre en el idioma del jugador.
fn traducir(host: &dyn ClientHost, texto: &str) -> String {
    con_nombres(texto, &|clase, id| {
        let clases: &[&str] = match clase {
            "fluido" => &["block", "fluid", "fluid_type"],
            "efecto" => &["effect"],
            "criatura" => &["entity"],
            _ => &["item", "block"],
        };
        let id = id.replace(':', ".").replace('/', ".");
        clases.iter().find_map(|c| host.translate(&format!("{c}.{id}")))
    })
}

/// Una ficha: huecos arriba y su texto debajo, o al lado si es corto.
struct Ficha {
    entra: Vec<Vec<Ingrediente>>,
    sale: Vec<Vec<Ingrediente>>,
    texto: String,
    al_lado: bool,
}

fn dibujar(ficha: &Ficha, lienzo: &mut dyn DrawContext, [x, y]: [f32; 2], [ancho, alto]: [i32; 2]) {
    let gris = 0xff40_4040;
    if ficha.al_lado {
        lienzo.text(&ficha.texto, [x + 24.0, y + 5.0], gris, false);
        return;
    }
    let con_huecos = !ficha.entra.is_empty() || !ficha.sale.is_empty();
    if !ficha.entra.is_empty() && !ficha.sale.is_empty() {
        lienzo.text("→", [x + (ancho / 2 - 4) as f32, y + 5.0], gris, false);
    }
    let arriba = if con_huecos { 22 } else { 2 };
    let caben = ((alto - arriba) / LINEA) as usize;
    let Ok(fuente) = Identifier::parse("minecraft:default") else { return };
    let lineas = lienzo.wrap_text(&Text::literal(ficha.texto.clone()), ancho as f32).unwrap_or_default();
    for (i, linea) in lineas.iter().take(caben).enumerate() {
        let _ = lienzo.text_with_font(&fuente, linea, [x, y + (arriba + i as i32 * LINEA) as f32], gris, false);
    }
}

fn categoria(tipo: String, titulo: String, tamano: [i32; 2], icono: Option<Ingrediente>) -> Categoria {
    (
        (tipo, Text::literal(titulo), tamano, icono.map(|i| (None, Some(i))), true),
        Arc::new(move |receta, _| {
            let mut huecos: Vec<Hueco> = Vec::new();
            if let Some(f) = receta.1.downcast_ref::<Ficha>() {
                let mitad = tamano[0] / 2;
                for (papel, lado, desde) in [(0u8, &f.entra, 1), (1, &f.sale, mitad + 13)] {
                    // Tres por lado: es lo que cabe; el texto lo dice todo.
                    for (i, cosas) in lado.iter().take(3).enumerate() {
                        huecos.push((papel, [desde + i as i32 * 18, 1, 16, 16], cosas.clone(), None, Vec::new(), [true, false], 0));
                    }
                }
            }
            (huecos, Vec::new(), None, None, Vec::new())
        }),
        Arc::new(move |receta, _, lienzo: &mut dyn DrawContext, sitio, _, _| {
            if let Some(f) = receta.1.downcast_ref::<Ficha>() {
                dibujar(f, lienzo, sitio, tamano);
            }
        }),
        Arc::new(move |receta, _, [_, y]| {
            // El texto entero, por si no cabe.
            receta.1.downcast_ref::<Ficha>().filter(|f| !f.al_lado && y >= 22.0).map(|f| Text::literal(f.texto.clone())).into_iter().collect()
        }),
        Arc::new(|_, _, _| {}),
        Arc::new(|_| false),
        Arc::new(|_, _| None),
        Arc::new(|_, _| true),
    )
}

type Estaciones = Vec<(String, Vec<Ingrediente>)>;

pub fn anadir(host: &dyn ClientHost, exc: &Excepciones, categorias: &mut Vec<Categoria>, recetas: &mut Vec<(String, Vec<Receta>)>, estaciones: &mut Estaciones) {
    if exc.apaga_tipo(TIPO) {
        return;
    }
    let texto = LLEGADO.lock().unwrap_or_else(|e| e.into_inner()).completo.clone();
    let todo: Value = serde_json::from_str(&texto).unwrap_or_default();
    // El servidor ya mandó los textos en el idioma del jugador.
    let titulo = |es: &str, en: &str| if todo["en"] == true { en } else { es }.to_owned();
    let lista = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let reglas: Vec<Receta> = lista(&todo["reglas"])
        .iter()
        .filter_map(|r| {
            let lado = |campo: &str| lista(&r[campo]).iter().filter_map(|v| hueco(host, v)).collect();
            let ficha = Ficha { entra: lado("entra"), sale: lado("sale"), texto: traducir(host, r["texto"].as_str()?), al_lado: false };
            Some((r["id"].as_str().map(|id| format!("{TIPO}/{id}")), Arc::new(ficha) as Carga))
        })
        .collect();
    if !reglas.is_empty() {
        let pila = item(host, ESTACION).map(|p| (Some(p), None, None));
        categorias.push(categoria(TIPO.to_owned(), titulo("Conexiones", "Connections"), TAMANO, pila.clone()));
        estaciones.extend(pila.map(|p| (TIPO.to_owned(), vec![p])));
        recetas.push((TIPO.to_owned(), reglas));
    }
    for valor in lista(&todo["valores"]) {
        let (Some(id), Some(nombre)) = (valor["id"].as_str(), valor["titulo"].as_str()) else { continue };
        let mut objetos: Vec<(i64, String, ItemStack)> = valor["tabla"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(objeto, n)| Some((n.as_i64()?, objeto.clone(), item(host, objeto)?)))
            .collect();
        objetos.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let Some((_, _, primero)) = objetos.first() else { continue };
        let tipo = format!("puente:valor/{}", id.replace(':', "."));
        categorias.push(categoria(tipo.clone(), format!("{}: {nombre}", titulo("Valor", "Value")), [120, 18], Some((Some(primero.clone()), None, None))));
        let fichas = objetos.into_iter().map(|(n, objeto, pila)| {
            let ficha = Ficha { entra: vec![vec![(Some(pila), None, None)]], sale: Vec::new(), texto: format!("= {n}"), al_lado: true };
            (Some(format!("{tipo}/{}", objeto.replace(':', "."))), Arc::new(ficha) as Carga)
        });
        recetas.push((tipo.clone(), fichas.collect()));
    }
}
