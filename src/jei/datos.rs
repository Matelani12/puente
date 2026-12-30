//! Lectura y comprobación de `<mod>:recetas_v1`, sin el juego (se prueba aparte).
use mod_api::serde_json::{self, Map, Value};
use std::collections::BTreeSet;

pub const MAX_BYTES: usize = 4096;
pub const MAX_PARTES: usize = 16;
pub const MAX_POR_MOD: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub enum Cosa {
    Item(String),
    Etiqueta(String),
    Fluido(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Parte {
    pub cosa: Cosa,
    /// Objetos, o mB si es un fluido.
    pub cantidad: u32,
    pub probabilidad: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Declarada {
    pub estacion: String,
    pub titulo: String,
    pub entradas: Vec<Parte>,
    pub salidas: Vec<Parte>,
}

fn id_valido(id: &str) -> bool {
    let bien = |s: &str, barra: bool| {
        !s.is_empty()
            && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b) || (barra && b == b'/'))
    };
    id.split_once(':').is_some_and(|(a, b)| bien(a, false) && bien(b, true))
}

fn parte(v: &Value) -> Result<Parte, String> {
    let o = v.as_object().ok_or("cada parte es un objeto")?;
    let nombres = ["item", "etiqueta", "fluido"].iter().filter(|n| o.contains_key(**n)).count();
    if nombres != 1 {
        return Err("cada parte lleva exactamente uno de item, etiqueta o fluido".into());
    }
    let id = |n: &str| -> Result<String, String> {
        let id = o[n].as_str().ok_or_else(|| format!("«{n}» no es un texto"))?;
        let id = id.trim_start_matches('#');
        if id_valido(id) { Ok(id.to_owned()) } else { Err(format!("id mal escrito: «{id}» (falta el mod delante)")) }
    };
    let fluido = o.contains_key("fluido");
    let (campo, maximo, defecto) = if fluido { ("mb", 1_000_000, 1000) } else { ("cantidad", 99, 1) };
    let cantidad = match o.get(campo) {
        None => defecto,
        Some(n) => n.as_u64().filter(|n| (1..=maximo).contains(n)).ok_or_else(|| format!("«{campo}» fuera de 1..{maximo}"))? as u32,
    };
    let probabilidad = match o.get("probabilidad") {
        None => None,
        Some(n) => Some(n.as_f64().filter(|p| *p > 0.0 && *p <= 1.0).ok_or("«probabilidad» fuera de 0..1")?),
    };
    let cosa = if fluido {
        Cosa::Fluido(id("fluido")?)
    } else if o.contains_key("item") {
        Cosa::Item(id("item")?)
    } else {
        Cosa::Etiqueta(id("etiqueta")?)
    };
    Ok(Parte { cosa, cantidad, probabilidad })
}

fn lado(o: &Map<String, Value>, nombre: &str) -> Result<Vec<Parte>, String> {
    let Some(v) = o.get(nombre) else { return Ok(Vec::new()) };
    let lista = v.as_array().ok_or_else(|| format!("«{nombre}» no es una lista"))?;
    if lista.len() > MAX_PARTES {
        return Err(format!("«{nombre}» tiene más de {MAX_PARTES}"));
    }
    lista.iter().map(parte).collect()
}

pub fn leer(texto: &str) -> Result<Declarada, String> {
    if texto.len() > MAX_BYTES {
        return Err(format!("más de {MAX_BYTES} bytes"));
    }
    let v: Value = serde_json::from_str(texto).map_err(|e| format!("no es JSON: {e}"))?;
    let o = v.as_object().ok_or("no es un objeto JSON")?;
    let campo = |n: &str| o.get(n).and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or_else(|| format!("falta «{n}»"));
    let estacion = campo("estacion")?;
    if !id_valido(estacion) {
        return Err(format!("estación mal escrita: «{estacion}»"));
    }
    let titulo = campo("titulo")?;
    if titulo.chars().count() > 64 {
        return Err("«titulo» tiene más de 64 letras".into());
    }
    let (entradas, salidas) = (lado(o, "entradas")?, lado(o, "salidas")?);
    if salidas.is_empty() {
        return Err("sin «salidas»".into());
    }
    if entradas.is_empty() {
        return Err("sin «entradas»".into());
    }
    Ok(Declarada { estacion: estacion.to_owned(), titulo: titulo.to_owned(), entradas, salidas })
}

/// Lo que toma y lo que da una receta, ya sin etiquetas (`item:ns:x`, `fluid:ns:y`).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Huella {
    pub toma: BTreeSet<String>,
    pub da: BTreeSet<String>,
}

/// Huella de un archivo de receta de tipo propio. `ver(id, es_etiqueta)` dice a
/// qué objetos o fluidos se refiere un texto; vacío si no es ninguno.
pub fn huella_json(json: &Value, ver: &dyn Fn(&str, bool) -> Vec<String>) -> Huella {
    fn andar(v: &Value, sale: bool, etiqueta: bool, fondo: usize, ver: &dyn Fn(&str, bool) -> Vec<String>, h: &mut Huella) {
        if fondo > 6 {
            return;
        }
        match v {
            Value::String(s) => {
                let (s, tag) = match s.strip_prefix('#') {
                    Some(s) => (s, true),
                    None => (s.as_str(), etiqueta),
                };
                let donde = if sale { &mut h.da } else { &mut h.toma };
                donde.extend(ver(s, tag));
            }
            Value::Array(a) => a.iter().for_each(|v| andar(v, sale, etiqueta, fondo + 1, ver, h)),
            Value::Object(o) => {
                for (nombre, v) in o {
                    let n = nombre.to_ascii_lowercase();
                    if fondo == 0 && ["type", "group", "category", "pattern"].contains(&n.as_str()) || n.contains("condition") {
                        continue;
                    }
                    let sale = sale || ["output", "result", "product", "drops"].iter().any(|p| n.contains(p));
                    andar(v, sale, n.contains("tag"), fondo + 1, ver, h);
                }
            }
            _ => {}
        }
    }
    let mut h = Huella::default();
    andar(json, false, false, 0, ver, &mut h);
    h
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use mod_api::serde_json::json;

    const BUENA: &str = r##"{"estacion":"m:altar","titulo":"Altar","entradas":[{"item":"minecraft:stick","cantidad":2},{"etiqueta":"#c:ingots/iron"},{"fluido":"minecraft:lava","mb":250}],"salidas":[{"item":"m:x","probabilidad":0.5}]}"##;

    #[test]
    fn lee_una_buena() {
        let r = leer(BUENA).unwrap();
        assert_eq!(r.entradas.len(), 3);
        assert_eq!(r.entradas[0].cantidad, 2);
        assert_eq!(r.entradas[1].cosa, Cosa::Etiqueta("c:ingots/iron".into()));
        assert_eq!(r.entradas[2].cantidad, 250);
        assert_eq!(r.salidas[0].probabilidad, Some(0.5));
    }

    #[test]
    fn rechaza_con_motivo() {
        let base: Value = serde_json::from_str(BUENA).unwrap();
        let con = |campo: &str, v: Value| {
            let mut b = base.clone();
            b[campo] = v;
            leer(&b.to_string()).unwrap_err()
        };
        assert!(leer("{no").unwrap_err().contains("JSON"));
        assert!(con("estacion", json!("altar")).contains("estación"));
        assert!(con("titulo", json!(3)).contains("titulo"));
        assert!(con("salidas", json!([])).contains("salidas"));
        assert!(con("entradas", json!("x")).contains("lista"));
        assert!(con("salidas", json!([{"item":"m:x","cantidad":100}])).contains("cantidad"));
        assert!(con("salidas", json!([{"item":"m:x","fluido":"m:y"}])).contains("exactamente"));
        assert!(con("salidas", json!([{"item":"sinmod"}])).contains("id mal escrito"));
        assert!(con("salidas", json!([{"item":"m:x","probabilidad":2}])).contains("probabilidad"));
        assert!(con("entradas", Value::Array(vec![json!({"item":"m:x"}); 17])).contains("16"));
        assert!(leer(&" ".repeat(5000)).unwrap_err().contains("bytes"));
    }

    #[test]
    fn huella_separa_lo_que_entra_y_sale() {
        let ver = |s: &str, tag: bool| match (s, tag) {
            ("t:maderas", true) => vec!["item:m:roble".to_owned(), "item:m:pino".to_owned()],
            ("m:agua", false) => vec!["fluid:m:agua".to_owned()],
            ("m:x", false) => vec!["item:m:x".to_owned()],
            _ => Vec::new(),
        };
        let h = huella_json(
            &json!({"type":"m:x","ingredients":[{"tag":"t:maderas","count":2}],"fluid_input":{"fluid":"m:agua"},"results":[{"id":"m:x"}]}),
            &ver,
        );
        assert_eq!(h.toma.len(), 3);
        assert_eq!(h.da.iter().collect::<Vec<_>>(), ["item:m:x"]);
    }
}
