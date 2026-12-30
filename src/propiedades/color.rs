//! El color de un dibujo PNG, sin el juego: para pintar cosas de un material que no trae dibujo propio.

/// Más grande no es el dibujo de un objeto.
const LADO: usize = 1024;

struct Bits<'a> {
    de: &'a [u8],
    en: usize,
}

impl Bits<'_> {
    fn uno(&mut self) -> Option<u32> {
        let b = self.de.get(self.en / 8)? >> (self.en % 8) & 1;
        self.en += 1;
        Some(u32::from(b))
    }
    fn varios(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0, |v, i| Some(v | self.uno()? << i))
    }
    /// Un símbolo de un código Huffman canónico.
    fn simbolo(&mut self, (cuantos, orden): &(Vec<u32>, Vec<usize>)) -> Option<usize> {
        let (mut codigo, mut primero, mut indice) = (0u32, 0u32, 0u32);
        for n in &cuantos[1..] {
            codigo |= self.uno()?;
            if codigo < primero + n {
                return orden.get((indice + codigo - primero) as usize).copied();
            }
            indice += n;
            primero = (primero + n) << 1;
            codigo <<= 1;
        }
        None
    }
}

fn huffman(largos: &[u32]) -> (Vec<u32>, Vec<usize>) {
    let mut cuantos = vec![0; 16];
    largos.iter().for_each(|l| cuantos[*l as usize] += 1);
    cuantos[0] = 0;
    let mut orden: Vec<usize> = (0..largos.len()).filter(|i| largos[*i] > 0).collect();
    orden.sort_by_key(|i| largos[*i]);
    (cuantos, orden)
}

/// Descomprime «deflate» (RFC 1951), sin pasar de `tope` bytes.
fn inflar(de: &[u8], tope: usize) -> Option<Vec<u8>> {
    const LARGOS: [(u32, u32); 29] = [
        (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0), (11, 1), (13, 1), (15, 1), (17, 1), (19, 2), (23, 2), (27, 2),
        (31, 2), (35, 3), (43, 3), (51, 3), (59, 3), (67, 4), (83, 4), (99, 4), (115, 4), (131, 5), (163, 5), (195, 5), (227, 5), (258, 0),
    ];
    const ORDEN: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let mut b = Bits { de, en: 0 };
    let mut sale: Vec<u8> = Vec::new();
    loop {
        let ultimo = b.uno()? == 1;
        let (letras, distancias) = match b.varios(2)? {
            0 => {
                let i = b.en.div_ceil(8);
                let n = usize::from(u16::from_le_bytes([*de.get(i)?, *de.get(i + 1)?]));
                sale.extend(de.get(i + 4..i + 4 + n)?);
                b.en = (i + 4 + n) * 8;
                if sale.len() > tope {
                    return None;
                }
                if ultimo {
                    return Some(sale);
                }
                continue;
            }
            1 => {
                let fijos: Vec<u32> = (0..288).map(|i| match i { 0..144 => 8, 144..256 => 9, 256..280 => 7, _ => 8 }).collect();
                (huffman(&fijos), huffman(&[5; 30]))
            }
            2 => {
                let (l, d, c) = (b.varios(5)? as usize + 257, b.varios(5)? as usize + 1, b.varios(4)? as usize + 4);
                let mut cortos = [0; 19];
                for i in &ORDEN[..c] {
                    cortos[*i] = b.varios(3)?;
                }
                let codigo = huffman(&cortos);
                let mut largos: Vec<u32> = Vec::new();
                while largos.len() < l + d {
                    let (valor, veces) = match b.simbolo(&codigo)? {
                        16 => (*largos.last()?, 3 + b.varios(2)?),
                        17 => (0, 3 + b.varios(3)?),
                        18 => (0, 11 + b.varios(7)?),
                        n => (n as u32, 1),
                    };
                    largos.extend(std::iter::repeat_n(valor, veces as usize));
                }
                (huffman(largos.get(..l)?), huffman(largos.get(l..l + d)?))
            }
            _ => return None,
        };
        loop {
            match b.simbolo(&letras)? {
                256 => break,
                s if s < 256 => sale.push(s as u8),
                s => {
                    let (base, mas) = *LARGOS.get(s - 257)?;
                    let largo = base + b.varios(mas)?;
                    let d = b.simbolo(&distancias)? as u32;
                    let atras = if d < 4 { d + 1 } else { let mas = d / 2 - 1; ((2 + d % 2) << mas) + 1 + b.varios(mas)? };
                    let desde = sale.len().checked_sub(atras as usize)?;
                    (0..largo as usize).for_each(|i| sale.push(sale[desde + i]));
                }
            }
            if sale.len() > tope {
                return None;
            }
        }
        if ultimo {
            return Some(sale);
        }
    }
}

/// Los puntos de un PNG normal (no entrelazado), como `[r, g, b, a]`.
fn puntos(png: &[u8]) -> Option<Vec<[u8; 4]>> {
    let mut resto = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let (mut cabecera, mut paleta, mut claros, mut datos) = (None, &[][..], &[][..], Vec::new());
    while let Some(largo) = resto.first_chunk::<4>() {
        let largo = u32::from_be_bytes(*largo) as usize;
        let (nombre, trozo) = (resto.get(4..8)?, resto.get(8..8usize.checked_add(largo)?)?);
        match nombre {
            b"IHDR" => cabecera = Some(trozo),
            b"PLTE" => paleta = trozo,
            b"tRNS" => claros = trozo,
            b"IDAT" => datos.extend(trozo),
            b"IEND" => break,
            _ => {}
        }
        resto = resto.get(largo + 12..)?;
    }
    let c = cabecera?;
    let lado = |i: usize| Some(u32::from_be_bytes(*c.get(i..)?.first_chunk()?) as usize).filter(|n| (1..=LADO).contains(n));
    let (ancho, alto) = (lado(0)?, lado(4)?);
    let (hondo, tipo) = (usize::from(*c.get(8)?), *c.get(9)?);
    if *c.get(12)? != 0 || !matches!(hondo, 1 | 2 | 4 | 8 | 16) {
        return None;
    }
    let canales = match tipo { 0 | 3 => 1, 2 => 3, 4 => 2, 6 => 4, _ => return None };
    let fila = (ancho * canales * hondo).div_ceil(8);
    let paso = (canales * hondo).div_ceil(8);
    let crudo = inflar(datos.get(2..)?, (fila + 1) * alto)?;
    let mut antes = vec![0u8; fila];
    let mut salen = Vec::with_capacity(ancho * alto);
    for linea in crudo.chunks_exact(fila + 1).take(alto) {
        let mut esta = linea[1..].to_vec();
        for i in 0..fila {
            let a = if i >= paso { i32::from(esta[i - paso]) } else { 0 };
            let (b, c) = (i32::from(antes[i]), if i >= paso { i32::from(antes[i - paso]) } else { 0 });
            let suma = match linea[0] {
                0 => 0,
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
                }
                _ => return None,
            };
            esta[i] = esta[i].wrapping_add(suma as u8);
        }
        // Un número del punto `x`, canal `k`: los de 16 bits se quedan con el byte alto.
        let lee = |x: usize, k: usize| match hondo {
            8 => esta[x * canales + k],
            16 => esta[(x * canales + k) * 2],
            h => esta[x * h / 8] >> (8 - h - x * h % 8) & ((1 << h) - 1),
        };
        let gris = |v: u8| if hondo < 8 { (u32::from(v) * 255 / ((1 << hondo) - 1)) as u8 } else { v };
        for x in 0..ancho {
            salen.push(match tipo {
                0 => { let g = gris(lee(x, 0)); [g, g, g, if hondo <= 8 && claros.get(1) == Some(&lee(x, 0)) { 0 } else { 255 }] }
                2 => {
                    let p = [lee(x, 0), lee(x, 1), lee(x, 2)];
                    let nada = hondo == 8 && claros.len() == 6 && [claros[1], claros[3], claros[5]] == p;
                    [p[0], p[1], p[2], if nada { 0 } else { 255 }]
                }
                3 => { let i = usize::from(lee(x, 0)); let p = paleta.get(i * 3..i * 3 + 3)?; [p[0], p[1], p[2], claros.get(i).copied().unwrap_or(255)] }
                4 => { let g = lee(x, 0); [g, g, g, lee(x, 1)] }
                _ => [lee(x, 0), lee(x, 1), lee(x, 2), lee(x, 3)],
            });
        }
        antes = esta;
    }
    (salen.len() == ancho * alto).then_some(salen)
}

/// El color que da un dibujo a primera vista: la media de su mitad más clara, sin los brillos ni
/// los bordes oscuros. `RRGGBB`.
pub fn de_png(png: &[u8]) -> Option<String> {
    let mut p: Vec<[u8; 4]> = puntos(png)?.into_iter().filter(|p| p[3] > 127).collect();
    if p.is_empty() {
        return None;
    }
    p.sort_by_key(|p| u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114);
    let medio = &p[p.len() / 2..(p.len() * 9 / 10).max(p.len() / 2 + 1)];
    let media = |k: usize| medio.iter().map(|p| usize::from(p[k])).sum::<usize>() / medio.len();
    Some(format!("{:02X}{:02X}{:02X}", media(0), media(1), media(2)))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Dibujos hechos con Python (`zlib`), 4×4: cada punto `[40·x, 60·y, 200]`, con las cinco clases de filtro posibles.
    const COLOR: &[u8] = include_bytes!("pruebas_png/rgb.png");
    const PALETA: &[u8] = include_bytes!("pruebas_png/paleta.png");

    #[test]
    fn lee_los_puntos() {
        let bien: Vec<[u8; 4]> = (0..5).flat_map(|y| (0..4).map(move |x| [40 * x, 60 * y, 200, 255])).collect();
        assert_eq!(puntos(COLOR), Some(bien));
        // Paleta de 4 colores a 2 bits; el primero es transparente.
        let p = puntos(PALETA).unwrap();
        assert_eq!((p.len(), p[0], p[1], p[2]), (4096, [0, 0, 0, 0], [255, 0, 0, 255], [0, 255, 0, 255]));
    }

    #[test]
    fn lo_roto_no_es_un_color() {
        assert_eq!(de_png(b"nada"), None);
        for corte in 0..COLOR.len() - 12 {
            assert_eq!(de_png(&COLOR[..corte]), None, "{corte}");
        }
        // Cambiar cualquier byte puede dar otro color, pero nunca un fallo.
        for i in 0..PALETA.len() {
            for v in [0, 1, 127, 255] {
                let mut otro = PALETA.to_vec();
                otro[i] = v;
                let _ = de_png(&otro);
            }
        }
    }

    #[test]
    fn el_color_no_cuenta_lo_transparente() {
        assert_eq!(de_png(PALETA).as_deref().map(str::len), Some(6));
        assert_eq!(de_png(COLOR).unwrap()[4..], *"C8");
    }
}
