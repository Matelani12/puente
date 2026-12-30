//! Los botones táctiles sin el juego: qué textos pueden ser teclas y la distribución con sus botones.
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// El juego no admite más botones propios que estos.
const TOPE: usize = 64;
/// Alto del botón y cuántas veces más ancho es, en partes de la pantalla.
const ALTO: f64 = 0.085;
const ANCHO: f64 = 1.9;
/// La pantalla más cuadrada que se espera: en las más alargadas sobra sitio.
const FORMA: f64 = 16.0 / 9.0;

/// Una tecla elegida: `mod:tecla`, la que pulsa y su nombre.
#[derive(Clone, Debug, PartialEq)]
pub struct Boton {
    pub id: String,
    pub clave: String,
    pub nombre: String,
}

/// Los botones del puente llevan una marca en el color de su sombra, que no se dibuja y el juego guarda tal
/// cual: transparente, `9E` y un resumen de `mod:tecla`. Así se reconocen aunque el jugador los cambie.
fn marca(id: &str) -> u64 {
    let resumen = id.bytes().fold(0x811C_9DC5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    0x009E_0000 | u64::from((resumen >> 16) ^ (resumen & 0xFFFF))
}

fn marcas(boton: &Value) -> BTreeSet<u64> {
    let sitios = boton["layouts"].as_array().into_iter().flatten();
    sitios.filter_map(|p| p["shadow_color"].as_u64()).filter(|c| c >> 16 == 0x9E).collect()
}

/// Los nombres internos que puede tener la tecla de ese texto. Vacío si no parece de una tecla.
pub fn posibles(texto: &str) -> Vec<String> {
    let partes: Vec<&str> = texto.split('.').collect();
    let de_tecla = partes.iter().any(|p| p.starts_with("key") || p.ends_with("key"));
    if !de_tecla || partes.len() < 2 || partes.iter().any(|p| p.starts_with("categor")) {
        return Vec::new();
    }
    let ultima = partes[partes.len() - 1];
    let mut v = vec![texto.to_owned(), partes[1..].join("."), ultima.to_owned(), con_guiones(ultima)];
    v.dedup();
    v
}

/// `toggleOverlay` → `toggle_overlay`.
fn con_guiones(t: &str) -> String {
    let mut s = String::new();
    for c in t.chars() {
        if c.is_ascii_uppercase() && !s.is_empty() {
            s.push('_');
        }
        s.push(c.to_ascii_lowercase());
    }
    s
}

/// Las teclas que el jugador cambió, de `sunrise-mods.txt` (`key.<mod>.<tecla>:key.keyboard.x`).
pub fn cambiadas(texto: &str) -> Vec<(&str, &str)> {
    texto.lines().filter_map(|l| l.strip_prefix("key.")?.split_once(':')?.0.split_once('.')).collect()
}

fn numero(v: &Value, clave: &str, si_no: f64) -> f64 {
    v[clave].as_f64().unwrap_or(si_no)
}

/// Lo que ocupa un botón ya puesto, si se ve jugando.
fn ocupa(p: &Value) -> Option<[f64; 4]> {
    if p["visible_in_game"] == false {
        return None;
    }
    let (x, y) = (p["center"][0].as_f64()?, p["center"][1].as_f64()?);
    let alto = numero(p, "size", 0.1);
    let (w, h) = (alto * numero(p, "width_ratio", 1.0) / FORMA, alto * numero(p, "height_ratio", 1.0));
    Some([x - w / 2.0, y - h / 2.0, w, h])
}

fn chocan(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// El primer hueco: por filas desde arriba, primero a la derecha. El centro queda libre para apuntar.
fn hueco(ocupado: &[[f64; 4]]) -> Option<[f64; 2]> {
    let (w, h) = (ALTO * ANCHO / FORMA, ALTO);
    (0..8).flat_map(|fila| [0.94, 0.845, 0.75, 0.06, 0.155, 0.25].map(|x| [x, 0.15 + f64::from(fila) * 0.1])).find(|c| {
        let este = [c[0] - w / 2.0, c[1] - h / 2.0, w, h];
        !ocupado.iter().any(|o| chocan(&este, o))
    })
}

/// Un botón nuevo con el aspecto normal del juego. Lo que falta lo pone el juego.
fn nuevo([x, y]: [f64; 2]) -> Value {
    json!({"center": [x, y], "size": ALTO, "width_ratio": ANCHO, "height_ratio": 1.0, "opacity": 0.65, "visible_in_game": true, "visible_in_menu": false})
}

/// Las primeras palabras que caben en tantas letras; si no cabe ni una, un trozo.
fn corto(t: &str, letras: usize) -> String {
    let t = t.trim();
    if t.chars().count() <= letras {
        return t.to_owned();
    }
    let trozo: String = t.chars().take(letras).collect();
    let entero = t.chars().nth(letras) == Some(' ');
    let hasta = if entero { trozo.len() } else { trozo.rfind(' ').unwrap_or(trozo.len()) };
    trozo[..hasta].trim_end().to_owned()
}

/// La distribución con un botón por cada tecla y cuántas no cupieron. Los botones del puente que ya
/// estaban siguen como el jugador los dejó, y los que son suyos no se tocan.
pub fn distribucion(base: &str, botones: &[Boton], id: &str, explica: &str) -> Result<(String, usize), String> {
    let mut v: Value = serde_json::from_str(base).map_err(|e| e.to_string())?;
    let todo: &mut Map<String, Value> = v.as_object_mut().ok_or("no es un objeto JSON")?;
    let hay = match todo.get("custom_buttons") {
        None => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err("«custom_buttons» no es una lista".into()),
    };
    let (mut mios, suyos): (Vec<Value>, Vec<Value>) = hay.into_iter().partition(|b| !marcas(b).is_empty());
    // Una tecla compartida por dos mods es un solo botón con los dos nombres.
    let mut juntos: Vec<(&str, Vec<&Boton>)> = Vec::new();
    for b in botones {
        match juntos.iter_mut().find(|(c, _)| *c == b.clave) {
            Some((_, v)) => v.push(b),
            None => juntos.push((&b.clave, vec![b])),
        }
    }
    // Primero los que ya tienen sitio: los nuevos van a los huecos que dejan.
    let viejos: Vec<Option<Value>> = juntos
        .iter()
        .map(|(_, quienes)| {
            let i = mios.iter().position(|m| quienes.iter().any(|b| marcas(m).contains(&marca(&b.id))))?;
            Some(mios.remove(i))
        })
        .collect();
    let filas = todo.get("layouts").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut ocupado: Vec<[f64; 4]> = filas.iter().filter_map(Value::as_array).flatten().filter_map(ocupa).collect();
    ocupado.extend(suyos.iter().chain(viejos.iter().flatten()).filter_map(|b| b["layouts"].as_array()).flatten().filter_map(ocupa));
    if let Some([x, y]) = todo.get("floating_menu_pos").and_then(|p| Some([p[0].as_f64()?, p[1].as_f64()?])) {
        ocupado.push([x - 0.04, y - 0.05, 0.08, 0.1]);
    }
    let (mut salen, mut sobran) = (suyos, 0);
    for ((clave, quienes), viejo) in juntos.into_iter().zip(viejos) {
        let sitio = || {
            let p = nuevo(hueco(&ocupado)?);
            Some(json!({"layouts": [p, p, p]}))
        };
        let Some(mut boton) = viejo.or_else(sitio).filter(|_| salen.len() < TOPE) else {
            sobran += quienes.len();
            continue;
        };
        let suyas: Vec<u64> = quienes.iter().take(3).map(|b| marca(&b.id)).collect();
        if marcas(&boton) != suyas.iter().copied().collect() {
            // El juego encoge el texto hasta que cabe: uno largo no se leería.
            let letras = if quienes.len() > 1 { 9 } else { 15 };
            boton["custom_label"] = json!(quienes.iter().map(|b| corto(&b.nombre, letras)).collect::<Vec<_>>().join(" / "));
        }
        boton["key"] = json!(clave);
        for (i, p) in boton["layouts"].as_array_mut().into_iter().flatten().enumerate() {
            ocupado.extend(ocupa(p));
            p["shadow_color"] = json!(suyas.get(i).unwrap_or(&suyas[0]));
        }
        salen.push(boton);
    }
    for (k, x) in [("custom_buttons", json!(salen)), ("preset_id", json!(id)), ("active_profile", json!(id)), ("preset_name", json!("Puente")), ("preset_description", json!(explica))] {
        todo.insert(k.to_owned(), x);
    }
    serde_json::to_string_pretty(&v).map(|t| (t, sobran)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn b(id: &str, clave: &str) -> Boton {
        Boton { id: id.into(), clave: clave.into(), nombre: id.to_uppercase() }
    }

    fn pon(base: &str, botones: &[Boton]) -> Vec<Value> {
        let (t, sobran) = distribucion(base, botones, "puente", "x").unwrap();
        assert_eq!(sobran, 0);
        serde_json::from_str::<Value>(&t).unwrap()["custom_buttons"].as_array().unwrap().clone()
    }

    fn con(botones: &[Value]) -> String {
        json!({"custom_buttons": botones}).to_string()
    }

    #[test]
    fn que_textos_son_teclas() {
        assert!(posibles("key.jei.toggleOverlay").contains(&"toggle_overlay".to_owned()));
        assert!(posibles("create.keyinfo.toolmenu").contains(&"toolmenu".to_owned()));
        assert!(posibles("key.categories.thaumcraft").is_empty());
        assert!(posibles("item.mod.espada").is_empty());
        assert_eq!(cambiadas("mod.a:true\nkey.a.b_c:key.keyboard.g\nkey.mal"), [("a", "b_c")]);
    }

    #[test]
    fn nombres_cortos() {
        for (largo, sale) in [("Zoom", "Zoom"), ("Cycle Item Display's Maps", "Cycle Item"), ("Abrir la bolsita ya", "Abrir la"), ("Interacción", "Interacci"), ("Zoom With Goggles", "Zoom With")] {
            assert_eq!(corto(largo, if largo.starts_with("Cycle") { 15 } else { 9 }), sale);
        }
    }

    #[test]
    fn botones_sin_taparse_y_sin_perder_nada() {
        let base = r#"{"otra": 7, "layouts": [[{"center": [0.92, 0.2], "size": 0.16}]], "floating_menu_pos": [0.44, 0.05],
            "custom_buttons": [{"key": "g", "custom_label": "mio", "layouts": [{"center": [0.06, 0.15], "size": 0.1}]}]}"#;
        let botones: Vec<Boton> = (0..9).map(|i| b(&format!("m:{i}"), &format!("t{i}"))).chain([b("n:g", "g"), b("o:g", "g")]).collect();
        let v: Value = serde_json::from_str(&distribucion(base, &botones, "puente", "x").unwrap().0).unwrap();
        assert_eq!((&v["otra"], &v["preset_id"]), (&json!(7), &json!("puente")));
        let salen = v["custom_buttons"].as_array().unwrap();
        assert_eq!((salen.len(), &salen[0]["custom_label"], &salen[10]["custom_label"]), (11, &json!("mio"), &json!("N:G / O:G")));
        let mut r: Vec<[f64; 4]> = salen.iter().map(|x| ocupa(&x["layouts"][0]).unwrap()).collect();
        r.push(ocupa(&v["layouts"][0][0]).unwrap());
        for (i, a) in r.iter().enumerate() {
            assert!(a[0] >= 0.0 && a[0] + a[2] <= 1.0 && a[1] + a[3] <= 1.0, "{a:?}");
            assert!(r[i + 1..].iter().all(|b| !chocan(a, b)), "{a:?}");
        }
    }

    #[test]
    fn lo_que_cambia_el_jugador_se_queda() {
        let mut hay = pon("{}", &[b("m:0", "a"), b("m:1", "b")]);
        hay[0]["layouts"][0]["center"] = json!([0.5, 0.5]);
        hay[0]["custom_label"] = json!("hola");
        hay[0]["always_visible"] = json!(true);
        // Añade uno propio con la misma tecla, y el mod cambia la suya.
        let propio = json!({"key": "a", "custom_label": "M:0", "layouts": [{"center": [0.1, 0.9], "size": 0.1, "shadow_color": 0x9600_0000_u32}]});
        hay.push(propio.clone());
        let sale = pon(&con(&hay), &[b("m:0", "z"), b("m:1", "b")]);
        assert_eq!((sale.len(), &sale[0], &sale[2]), (3, &propio, &hay[1]));
        let mut esperado = hay[0].clone();
        esperado["key"] = json!("z");
        assert_eq!(sale[1], esperado);
        // Quitar uno y ponerlo sobre la distribución de antes no lo repite; sin ninguno queda lo suyo.
        assert_eq!(pon(&con(&hay), &[b("m:1", "b")]).len(), 2);
        assert_eq!(pon(&con(&hay), &[b("m:0", "a"), b("m:1", "b")]).len(), 3);
        assert_eq!(pon(&con(&hay), &[]), [propio]);
    }

    #[test]
    fn dos_mods_que_dejan_de_compartir() {
        let junto = pon("{}", &[b("m:0", "a"), b("n:0", "a")]);
        let sale = pon(&con(&junto), &[b("m:0", "a"), b("n:0", "c")]);
        assert_eq!((sale.len(), &sale[0]["custom_label"], &sale[1]["custom_label"]), (2, &json!("M:0"), &json!("N:0")));
        assert_ne!(sale[0]["layouts"], sale[1]["layouts"]);
        assert!(!chocan(&ocupa(&sale[0]["layouts"][0]).unwrap(), &ocupa(&sale[1]["layouts"][0]).unwrap()));
        assert_eq!(pon(&con(&sale), &[b("m:0", "a"), b("n:0", "a")])[0]["custom_label"], "M:0 / N:0");
    }

    #[test]
    fn lo_que_no_cabe_o_no_se_entiende() {
        let muchos: Vec<Boton> = (0..99).map(|i| b(&format!("m:{i}"), &format!("t{i}"))).collect();
        assert_eq!(distribucion("{}", &muchos, "puente", "x").unwrap().1, 51);
        assert!(distribucion("[]", &[], "p", "x").is_err() && distribucion(r#"{"custom_buttons": 1}"#, &[], "p", "x").is_err());
    }
}
