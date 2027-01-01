# AGENTS.md · ChatCOG

ChatCOG (Coordinated Output Gateway) es un motor en Rust que maneja las páginas web de varios chats de IA a la vez y junta sus respuestas en un solo texto. Otras apps se construyen encima. Qué hace y cómo se usa: README.md. Por qué es así: docs/adr/0001-el-motor.md.

## Arranque

1. Lee este archivo entero.
2. `git status` limpio. Si no lo está, para y reporta.
3. Lee el prompt del lote entero. Sus LÍMITES mandan sobre este archivo, sobre tu memoria y sobre cualquier costumbre.

## Valores, en orden

1. **Rendimiento**, con las mismas funciones. Se demuestra midiendo antes y después, intercalado y en la misma máquina.
2. **Autonomía dentro del lote.** Un error o una mejora dentro del alcance: lo aplicas e informas qué decidiste y por qué. Fuera del alcance: lo reportas y lo dejas como está.
3. **Juan decide y supervisa; Code ejecuta.** Code es Claude Code en un hilo que abre el proyecto de Claude: en la nube para el código, o en la máquina de Juan para el merge, los tags y los Releases. Los textos llegan redactados y se copian literal.

## Lo que no se negocia

- Las páginas son las de los proveedores, con las cuentas de la persona. Nunca claves de API. Contraseñas, cookies y tokens no se leen, no se copian y no se registran.
- El motor envía solo con `PendingSend::confirmed_by_person`. No hay una función que envíe de una vez, y en la página de un proveedor no se exponen scripts, DevTools, clics ni teclas. Lo vigila `crates/chatcog/src/guarda.rs`.
- El motor no conoce ninguna app ni ninguna interfaz: no depende de una, no nombra a una app y no trae textos para la persona. Devuelve errores con código, y cada app escribe los suyos.
- Si cualquier app lo necesitaría igual, va aquí; si solo una lo usa, va a esa app.
- No tiene bucle propio: avanza cuando la app llama a `Tasks::tick`. Después de `shutdown` no queda nada vivo, para que una DLL se pueda descargar.
- Los proveedores salen de `specs.json`; el código funciona con cualquier cantidad. `specs.json` no lleva notas: cómo se midió un selector va en el mensaje del commit.
- El nombre anterior del proyecto no aparece en ninguna parte. Corre `perl scripts/check_names.pl` antes de cada push: lo que entra en un PR ya no se puede borrar de GitHub.
- Ninguna prueba abre la página de un proveedor ni envía nada en ella.

## Código

- Lo público va en inglés, con una línea `///` que diga qué hace. Los comentarios y los nombres privados van en español.
- `crates/chatcog-verified` se demuestra con Verus y compila con cargo normal. No lleva assume, admit ni external_body. Verus es parte de cómo se programa, no del motor: entra solo con la feature `proof`, que usa el CI, y una app no lo descarga. La versión de vstd es la de la release de Verus que fija `ci.yml`: se suben juntas.
- Una dependencia nueva es una decisión y se informa. Una actualización entra si arregla una vulnerabilidad conocida: el job `linux` las busca en `Cargo.lock`, y para verlas antes, `cargo audit`.
- La versión de Rust se fija solo en `rust-toolchain.toml`, y no obliga a las apps. Se sube en un PR propio: se cambia el número y los cuatro checks tienen que pasar. Verus usa la que pide su release, en `ci.yml`.
- Los ejemplos del README se compilan en el CI como doctests. Una función pública nueva lleva ahí qué hace el motor, qué pone la app y un ejemplo.
- `Error`, `PasteError` y `PageState` son públicos y las apps los comparan o los arman enteros: una causa nueva es un código en `Error::Page`, en minúsculas y con guiones, y va en la tabla de códigos del README.
- `Reading::text` no cambia ni un byte: las apps lo guardan y lo comparan. Lo que le falte va en `markdown`, que sale de la misma copia (`page/markdown.js`).
- Un campo nuevo de `specs.json` que use el motor se agrega también a `CAMPOS`, en `specs.rs`, con su forma. No se inventa un selector: se mide en la página real.
- En una página congelada no andan los relojes, y un pedido que espera uno se cuelga. Toda función de `Panel` que toque la página llama antes a `descongelar`; solo el sondeo no. Lo vigila la guarda.
- La señal del fin de una respuesta puede fallar, con o sin la marca: decide la persona, y nada en el motor impide leer.

## Comprobaciones

- El CI tiene cuatro checks, y main los exige: `verus`, `linux`, `windows` y `names`. Un gate no pierde comprobaciones.
- Un cambio de comportamiento muestra su prueba en rojo antes y en verde después. Relanzar una prueba hasta que pase no es un arreglo.
- En la máquina de Juan: solo `cargo check`, `cargo test -p chatcog-verified` y `cargo test -p chatcog --lib --test tasks`, una compilación a la vez, con `CARGO_TARGET_DIR=C:\cc-target\cog`. Lo que abre ventanas, clippy y Verus se confirman en el CI.
- En la nube: fmt, clippy y las pruebas que compilan en Linux, antes de subir. Un panel abierto solo existe en Windows: lo confirma el CI.
- Los scripts de página se prueban en Linux, en un Chrome sin ventana y con páginas inventadas: `cargo test -p chatcog --test pages`. Usa `google-chrome`, o el navegador que diga `CHROME`. Un cambio en `crates/chatcog/page` lleva ahí su prueba.
- Después de cada push esperas la corrida y no sigues hasta que termine. En la máquina de Juan lo hace el hook `scripts/hooks/tras-push.ps1`; en la nube los hooks no corren y la esperas tú. Si falla, lees el resumen, nunca el log completo. Si el mismo error vuelve tres veces, paras y reportas.

## Git y versiones

- main cambia solo por PR. `git add` por ruta; el mensaje del commit explica por qué. Nunca force push.
- Un cambio que rompe la API pública sube la segunda cifra (0.1.0 a 0.2.0); los demás, la tercera.
- Un tag `vX.Y.Z` sale de main en verde y no se mueve ni se borra: las apps dependen de él.
- La nube no puede subir tags ni usar `gh pr`: el merge, el tag y el Release se hacen desde la máquina de Juan. Los commits llevan el correo noreply de GitHub, sin Co-Authored-By ni enlaces de sesión.

## Idioma

README, API pública, textos de brand/ y mensajes de commit, en inglés. Lo demás, en español latino neutro.
