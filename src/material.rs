//! Lo que el propio puente ofrece, por la misma puerta que un mod y fuera del núcleo:
//! `puente:material` a partir de las etiquetas `c:ingots/<metal>`, y lo de `auto` y `formas`.
use crate::{formas, propiedades};
use mod_api::{Identifier, ServerHost, TagMembers};
use serde_json::{Value, json};

pub const TIPO: &str = "puente:material";
const PREFIJO: &str = "c:ingots/";

pub fn puerta(host: &mut dyn ServerHost, op: &str, entrada: &str) -> Result<String, String> {
    match op {
        "anuncio" => Ok(json!({
            "contrato": [1, 0], "mod": "puente", "version": env!("CARGO_PKG_VERSION"),
            "datos": std::iter::once(TIPO)
                .chain([propiedades::TIPO])
                .chain(crate::auto::TIPOS)
                .chain(formas::puro::FORMAS)
                .map(|t| json!({"tipo": t, "version": [1, 0]}))
                .collect::<Vec<_>>(),
            "servicios": formas::anuncio_de_servicios(),
            "escucha": [formas::puro::SUCESO],
        })
        .to_string()),
        "datos" => {
            let tipo = serde_json::from_str::<Value>(entrada).ok().and_then(|v| v["tipo"].as_str().map(str::to_owned));
            let entradas = match tipo.as_deref().and_then(|t| crate::auto::datos(t).or_else(|| formas::datos(t))) {
                Some(entradas) => entradas,
                None if tipo.as_deref() == Some(propiedades::TIPO) => {
                    let metales = metales(host)?;
                    propiedades::datos(host, &metales)
                }
                None => metales(host)?,
            };
            Ok(Value::Array(entradas).to_string())
        }
        "servicio" => {
            let v: Value = serde_json::from_str(entrada).map_err(|e| e.to_string())?;
            formas::servicio(host, v["nombre"].as_str().unwrap_or(""), &v["args"])
        }
        "aviso" => {
            let v: Value = serde_json::from_str(entrada).map_err(|e| e.to_string())?;
            formas::aviso(host, &v).map(|()| "{}".to_owned())
        }
        _ => Err(format!("el puente como mod no conoce «{op}»")),
    }
}

/// Un metal por cada etiqueta `c:ingots/<metal>` que tenga algún objeto.
fn metales(host: &mut dyn ServerHost) -> Result<Vec<Value>, String> {
    let objetos = Identifier::parse("minecraft:item").map_err(|_| "registro de objetos")?;
    let tags = host.tags();
    let mut nombres: Vec<String> = tags
        .registry_tag_names(&objetos)
        .ok_or("las etiquetas aún no están cargadas")?
        .iter()
        .map(ToString::to_string)
        .filter(|n| n.starts_with(PREFIJO))
        .collect();
    nombres.sort();
    let mut salida = Vec::new();
    for etiqueta in nombres {
        let Ok(id) = Identifier::parse(&etiqueta) else { continue };
        let TagMembers::Members(miembros) = tags.registry_tag(&objetos, &id) else { continue };
        if miembros.is_empty() {
            continue;
        }
        let mut items: Vec<String> = miembros.iter().map(ToString::to_string).collect();
        items.sort();
        salida.push(json!({"id": &etiqueta[PREFIJO.len()..], "valor": {"etiqueta": etiqueta, "items": items}}));
    }
    Ok(salida)
}

/// `/puente materiales`: lo que se sabe de cada metal.
pub fn materiales(host: &mut dyn ServerHost) -> Vec<String> {
    match metales(host) {
        Ok(m) => propiedades::informe(&propiedades::datos(host, &m)),
        Err(e) => vec![e],
    }
}
