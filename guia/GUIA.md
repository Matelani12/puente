# Conecta tu mod con el puente

Para autores de mods de Starling. Tu mod **no depende del puente**: si el jugador no lo tiene, todo sigue igual.
Los formatos exactos están en [CONTRATO.md](../CONTRATO.md). [English](GUIDE.md)

## ¿Qué necesitas?

| Tu mod tiene… | Haz esto |
|---|---|
| metales, gemas, polvos, maderas | paso 1, sin código |
| una máquina con recetas | paso 1, sin código |
| tanques o tuberías | la capacidad `FLUIDS` de Starling; no hace falta el puente |
| maná, calor, sed, presión… | pasos 2 y 3 |
| un metal con líquido propio | «Metal que nadie conocía» en el contrato |
| recetas hechas solo en código | «Recetas que solo existen en el código» en el contrato |

## 1. Materiales y recetas (sin código)

- **Nombres normales:** `tin_ingot`, `tin_nugget`, `tin_block`, `raw_tin`, `tin_ore`, `tin_dust`, `tin_plate`.
- **Tus propias etiquetas**, si puedes: tu lingote en `c:ingots/tin`. Lo ya etiquetado se respeta.
- **Recetas en archivos** (`data/<tu_mod>/recipe/*.json`): el puente y JEI las leen solos.
- **Pide etiquetas en las recetas** (`#c:ingots/tin`), no el objeto de un mod concreto.
- **¿Tienes una máquina?** Con recetas iguales para tres metales o más, el puente calcula las de metales nuevos.

> Si una receta pide una etiqueta que ningún archivo declara, el juego **no arranca** (Starling 0.9.3).
> Declárala aunque sea vacía: `data/c/tags/item/ingots/tin.json` con `{"values": []}`.

**Tu metal en las herramientas de otros mods (0.17.0).** Si tu mod tiene un pico (o hacha, pala, azada) que se repara con tu
lingote (`minecraft:repairable`), Puente averigua su durabilidad, velocidad, daño, nivel y color, y un mod que fabrique cosas
con materiales puede usarlo. Tinkers' 1.1.4 lo hace: cabezales, mangos y uniones de tu metal, pintados de su color.
Compruébalo con `/puente materiales`. Un metal sin herramienta propia no se ofrece: Puente no se inventa números.

**¿Tu mod fabrica cosas con materiales?** Pide `puente:propiedades` a la puerta de Puente y tendrás los metales de los demás
mods. Los campos y cómo pedir el color están en `CONTRATO.md`, última sección.

## 2. Una mecánica propia (una función)

[`plantilla/`](plantilla/) es un mod completo y pequeño. Para un mod nuevo, cópiala y cambia `mi_mod` por tu id.
Para un mod que ya tienes:

1. En `sunrise-mod.toml`, pon `"registries"` en `capabilities`. En `Cargo.toml`, `serde_json = "1"`.
2. Copia de `plantilla/src/lib.rs` el tipo `Puerta`, las dos constantes y las funciones `puente` y `puerta`.
3. Copia en tu `register` las dos líneas que registran la puerta.
4. Cambia `calma` por tu mecánica. Solo debe saber **leer** y **sumar**, y decir lo que cambió de verdad.
5. Cuando pase algo en tu mod, avisa como hace `avisar_de_un_susto`.

La plantilla guarda la calma solo en memoria: se pierde al cerrar el juego. Tu mod debe guardar la suya.

## 3. Únela con otras (una regla)

Un archivo en `data/<tu_mod>/puente/reglas/`. Esta da calma al comer:

    {"al_ocurrir": "puente:consumir", "suma": {"mi_mod:calma": 5}}

Y esta hace que el bloque conversor cambie 10 de energía por 1 de tu recurso (`mi_mod:mana`, un `puente:recurso`):

    {"convierte": "puente:energia", "en": "mi_mod:mana", "da": [10, 1]}

Ya puedes usar `puente:energia`, `puente:vida`, `puente:comida`, `puente:niveles`, `fluido:<id>` y `objeto:<id>`, y los
sucesos `puente:matar`, `puente:romper`, `puente:consumir` y `puente:fabricar`. Si nombras otro mod y no está, la regla
espera sin dar error. El jugador puede añadir o apagar reglas.

## 4. Conecta un mod que no conoce el puente (un archivo)

Muchos bloques guardan un número: agua, calor, combustible… Un **adaptador** lo convierte en una cantidad para las reglas.

1. Mira el bloque en el juego y escribe `/puente mira`. Salen sus números. Usa la máquina y vuelve a mirar: el que cambió es el tuyo.
2. Crea `data/<tu_mod>/puente/adaptadores/agua.json`:

       {"nombre": "Agua del crisol", "bloques": ["otro_mod:crisol"], "dato": "Water", "max": 1000}

3. Ya puedes usar `<tu_mod>:agua` en una regla.

`max` es lo que cabe. Si el bloque no guarda el número cuando está vacío, añade `"si_falta": 0`. Un número dentro de otro
va con punto: `"Tanque.Nivel"`. Si el otro mod vuelve a poner su número, el adaptador se apaga solo y `/puente` lo dice.

Vale también para lo que lleva el jugador. En vez de `bloques`, pon de dónde sale:

- `"de": "marcador"`: un marcador de `/scoreboard`; `dato` es su nombre. `{"nombre": "Maná", "de": "marcador", "dato": "mana", "max": 100}`
- `"de": "jugador"`: los datos sueltos que muchos mods dejan en cada jugador (`NeoForgeData`).

El jugador puede hacerlo todo **tocando** (con los trucos activados): Opciones → Mods → Puente → Config → «Conectar datos», o
`/puente conecta`. Sale lo que guarda el bloque que miras y lo que llevas tú. Usa la cosa y vuelve a abrirla: lo que cambió sale
arriba, en amarillo. Tócalo, elige un nombre y cuánto cabe, y ya sale en el conversor o en las mecánicas del jugador.
Un mod que solo lleva sus números por dentro (sin marcador ni datos a la vista) no se puede leer: ese tiene que hablar con el puente (parte 2).

También puede hacerlo con órdenes (hace falta ser operador), mirando el bloque:
`/puente adapta Water agua 1000` crea `mio:agua`, y `/puente desadapta agua` lo quita.

## 5. La pantalla del conversor

Toca el conversor con la mano. Verás cada cambio posible entre el bloque de detrás y el de delante, cuánto hay y si funciona.

- **Sí / No** lo enciende o apaga solo en ese conversor.
- **Sugerencias** (con los trucos activados): cambios ya pensados entre esos dos bloques. Toca «Usar» y listo.
  «Precio justo» sale de lo que cuesta fabricar cada cosa, también con máquinas de otros mods; «Precio aproximado», de cuánto cabe en el bloque.
- **Nueva conversión** (con los trucos activados): elige qué da y qué recibe. Si se conoce el precio, los números salen solos;
  cámbialos con − y + y toca «Crear».
  Vale para todos los conversores. Para dar un objeto nuevo, llévalo encima; para un líquido, lleva su cubo.
- **Quitar** borra una conversión hecha por ti.

## 6. La pantalla de las mecánicas del jugador

Une lo que lleva cada jugador (maná, sed, vida, comida, niveles…). Se abre con `/puente jugador`, o en Opciones → Mods → Puente →
Config → **Mecánicas del jugador**. Arriba sale cuánto tienes de cada cosa.

- **Nueva** (con los trucos activados): elige **Cuándo** pasa (cada cierto tiempo, mientras te agachas o al ocurrir algo de cualquier mod),
  qué **Te quita**, qué **Te da** (también efectos, como Velocidad) y, si quieres, **Solo si** tienes más o menos de algo. Abajo lees la regla entera.
- **Sí / No** la enciende o apaga, y **Quitar** borra las tuyas. Vale para todos los jugadores.

Tu mod no tiene que hacer nada: basta con que ofrezca su cantidad (`"donde": "jugador"`) o avise de su suceso.

## 7. Botones táctiles para las teclas de los mods

En un teléfono no hay teclado. En Opciones → Mods → Puente → Config → **Botones táctiles** sale cada tecla de tus mods:

1. Deja en **Sí** las que quieras como botón y toca **Guardar**.
2. En el menú de controles táctiles del juego elige la distribución **Puente**. Es una copia de la tuya con esos botones, y ahí mismo puedes moverlos.

Para quitarlos, elige otra vez tu distribución: el puente nunca la cambia. Tras cambiar algo y guardar, vuelve a elegir **Puente**.
Una tecla que comparten dos mods es un solo botón. Las que no tienen tecla, o piden dos a la vez, se arreglan antes en Controles.
Un mod con más de 8 teclas empieza sin botones.

Si haces un mod: registra tus teclas y ponles nombre en el archivo de idioma (`key.mi_mod.mi_tecla`, con el mismo nombre de la tecla al final). El puente las encuentra solo.

## 8. Compruébalo en el juego

| Orden | Qué dice |
|---|---|
| `/puente` | tu mod debe salir en «Sí»; si sale en «No», dice por qué |
| `/puente mecanicas` | tus cantidades, sucesos y valores |
| `/puente reglas` | cada regla: en marcha, esperando o mal, y por qué |
| `/puente auto` | qué etiquetó y qué recetas calculó |
| `/puente porque tin` | el motivo de cada objeto |

La lista entera queda en `sunrise-mods/puente-conexiones.txt`. Prueba tu mod también **sin** el puente.

## Errores típicos

- **Ids sin tu mod delante.** Siempre `mi_mod:algo`, salvo el `id` de cada dato, que va solo (`calma`).
- **Pedir datos demasiado pronto.** Espera al aviso `puente:listo`.
- **Llamar al puente con un `Mutex` cogido.** Puede bloquear el juego; suéltalo antes.
- **Usar `unwrap` con lo que llega de otro mod.** Trátalo como dudoso.
- **Cambiar algo que otros usan.** Si lo viejo deja de servir, sube el primer número de la versión; si solo añades, el segundo.
