//! Lo que el menú calcula sin el juego: con quién se une cada mod y el archivo donde se apagan.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Mod → con quién se une → cuántas cosas comparten.
pub type Parejas = BTreeMap<String, BTreeMap<String, usize>>;

pub fn unir<'a>(p: &mut Parejas, mods: impl IntoIterator<Item = &'a str>) {
    // Lo del puente y lo del jugador no es otro mod.
    let mods: BTreeSet<&str> = mods.into_iter().filter(|m| !m.is_empty() && !["puente", "mio", "c"].contains(m)).collect();
    for a in &mods {
        for b in mods.iter().filter(|b| *b != a) {
            *p.entry((*a).to_owned()).or_default().entry((*b).to_owned()).or_default() += 1;
        }
    }
}

/// El mod de un id, también dentro de `objeto:mod:cosa` y `fluido:mod:cosa`.
pub fn mod_de(id: &str) -> &str {
    let id = id.strip_prefix("objeto:").or_else(|| id.strip_prefix("fluido:")).unwrap_or(id);
    id.split_once(':').map_or("", |(m, _)| m)
}

/// Los que más comparten, primero; el juego, al final.
pub fn con_quien(p: &Parejas, id: &str) -> Vec<String> {
    let mut v: Vec<(&String, usize)> = p.get(id).into_iter().flatten().map(|(m, n)| (m, *n)).collect();
    v.sort_by(|a, b| (a.0 == "minecraft").cmp(&(b.0 == "minecraft")).then(b.1.cmp(&a.1)).then(a.0.cmp(b.0)));
    v.into_iter().map(|(m, _)| m.clone()).collect()
}

/// El archivo de excepciones con ese mod apagado o encendido; lo demás se queda igual.
/// `None` si no hay que cambiar nada. Uno que no se entiende no se pisa.
pub fn poner_mod(texto: Option<&str>, id: &str, apagado: bool) -> Result<Option<String>, String> {
    let mut v: Value = texto.map_or_else(|| Ok(json!({})), serde_json::from_str).map_err(|e| e.to_string())?;
    let todo = v.as_object_mut().ok_or("no es un objeto JSON")?;
    if !todo.contains_key("mods") && !apagado {
        return Ok(None);
    }
    let mods = todo.entry("mods").or_insert_with(|| json!([])).as_array_mut().ok_or("«mods» no es una lista")?;
    let estaba = mods.iter().any(|m| m == id);
    if estaba == apagado {
        return Ok(None);
    }
    if apagado { mods.push(json!(id)) } else { mods.retain(|m| m != id) }
    serde_json::to_string_pretty(&v).map(Some).map_err(|e| e.to_string())
}

/// Los números que se eligen con − y +: del 1 al 10 y luego redondos.
pub const PASOS: [i64; 35] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 15, 16, 20, 25, 30, 32, 40, 50, 64, 75, 100, 144, 150, 200, 250, 300, 400, 500, 750, 1000, 2000, 5000, 10_000, 100_000,
];

/// Corta un texto que no cabe.
pub fn que_quepa(t: &str, ancho: f32, mide: impl Fn(&str) -> f32) -> String {
    if mide(t) <= ancho {
        return t.to_owned();
    }
    let mut letras: Vec<char> = t.chars().collect();
    while letras.pop().is_some() {
        let corto: String = letras.iter().collect::<String>().trim_end().to_owned() + "…";
        if mide(&corto) <= ancho {
            return corto;
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apagados(texto: &str) -> BTreeSet<String> {
        let v: Value = serde_json::from_str(texto).unwrap();
        v["mods"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn parejas() {
        let mut p = Parejas::new();
        unir(&mut p, ["a", "b", "minecraft", "a"]);
        unir(&mut p, ["a", "c1", "puente", "mio", ""]);
        unir(&mut p, ["a", "c1"]);
        assert_eq!(con_quien(&p, "a"), ["c1", "b", "minecraft"]);
        assert_eq!(con_quien(&p, "c1"), ["a"]);
        assert!(con_quien(&p, "puente").is_empty() && con_quien(&p, "z").is_empty());
        assert_eq!((mod_de("objeto:m:x"), mod_de("m:x"), mod_de("x")), ("m", "m", ""));
    }

    #[test]
    fn encender_y_apagar() {
        let uno = poner_mod(None, "a", true).unwrap().unwrap();
        assert_eq!(apagados(&uno), ["a".to_owned()].into());
        assert_eq!(poner_mod(Some(&uno), "a", true), Ok(None));
        assert_eq!(apagados(&poner_mod(Some(&uno), "a", false).unwrap().unwrap()), BTreeSet::new());
        assert_eq!(poner_mod(None, "a", false), Ok(None));
        let otro = poner_mod(Some(r#"{"objetos": ["m:x"], "mods": ["b"]}"#), "a", true).unwrap().unwrap();
        assert!(otro.contains("m:x") && apagados(&otro).len() == 2); // lo demás se queda
        assert!(poner_mod(Some("{mal"), "a", true).is_err());
        assert!(poner_mod(Some(r#"{"mods": 3}"#), "a", true).is_err());
    }

    #[test]
    fn cortar() {
        let mide = |t: &str| t.chars().count() as f32;
        assert_eq!(que_quepa("hola", 4.0, mide), "hola");
        assert_eq!(que_quepa("hola a todos", 6.0, mide), "hola…");
        assert_eq!(que_quepa("hola", 0.0, mide), "");
    }
}
