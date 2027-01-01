# Astreo

App personal de escritorio en Rust y GPUI.

## Instalar

Requiere un Mac con Apple Silicon y macOS 13 (Ventura) o posterior.

```bash
brew tap ross-cripto/astreo
brew install --cask astreo
```

También puedes descargar el DMG de [Releases](https://github.com/Ross-cripto/astreo/releases),
abrirlo y arrastrar Astreo a Applications. Mientras la app no tenga firma de
Developer ID, macOS puede pedir permiso la primera vez: ve a Ajustes del Sistema →
Privacidad y seguridad → «Abrir igualmente» (System Settings → Privacy & Security →
“Open Anyway”).

## Versiones

Cada push a `main` publica una versión `0.1.N`, donde `N` es el número de ejecución
del workflow de releases, con la etiqueta `v0.1.N`, un DMG y notas generadas.
El cask de Homebrew se actualiza con esa versión.

## App de desarrollo

Desde el árbol de trabajo local:

```bash
script/install-dev
```

Compila en modo debug, instala `Astreo Dev.app` en `~/Applications` y la abre.
Tiene nombre e identificador propios para usarla junto a la app publicada.
Instala también `~/.local/bin/astreo-dev`; añade `~/.local/bin` a tu `PATH`.
Puedes pasar `--release` para compilar con optimizaciones.

Para crear un bundle o un DMG sin instalar:

```bash
script/bundle-mac --dev
script/bundle-mac --release --version 0.1.0 --dmg
```

Los archivos se generan en `target/bundle`; usa `--out <directorio>` para cambiarlo.

## Desarrollo en macOS

Instala Rust estable (1.88 o posterior), Xcode y sus herramientas de línea de comandos.
Comprueba que `xcrun --find metal` encuentra el compilador de Metal.

Desde la raíz del proyecto, ejecuta `cargo run --locked` para abrir Astreo.
Usa `cargo test --locked` para ejecutar el objetivo de pruebas de Cargo y
`cargo fmt --check` para revisar el formato.

## Abrir

Abre un repositorio o uno de sus worktrees con **Abrir carpeta…** (`⌘O`),
arrastrando una carpeta a cualquier ventana, o desde la terminal:

```bash
astreo .
astreo /ruta/al/worktree
```

En desarrollo usa `astreo-dev .`, o `cargo run --locked -- /ruta/al/worktree`.
Astreo encuentra la raíz aunque abras una subcarpeta. Cada worktree tiene su
propia ventana; al volver a abrirlo se enfoca la existente. Inicio conserva los
últimos 12 worktrees.

La vista Fantasma muestra los cambios sin commitear (staged, unstaged y archivos
nuevos) frente a `HEAD`. El texto anterior aparece tenue y tachado sobre el
cambio. Pulsa un pliegue para leer las líneas sin cambios. Astreo es de solo
lectura del código: solo escribe las notas de revisión y su exclusión local de git;
no usa la red. Los cambios posteriores aparecen
en vivo; `⌘R` hace una recarga completa.

## Teclado

| Tecla | Acción |
|---|---|
| `⌘O` | Abrir carpeta |
| `⌘R` | Recargar el worktree o Inicio |
| `⌘K` | Abrir o cerrar «Comparar con», con el buscador enfocado |
| `⌘⇧O` | Abrir o cerrar la lista de worktrees |
| `⌘0` | Volver a sin commitear |
| `↑` / `↓`, `↵`, `Esc` en un menú | Elegir, confirmar y cerrar |
| `V` | Marcar visto y avanzar al siguiente pendiente; si ya estaba visto, quitar la marca sin avanzar |
| `T` | Alternar solo lo nuevo desde la copia vista y el diff completo frente a HEAD |
| `⌘J` | Ver lo nuevo; el archivo abierto tiene prioridad si cambió |
| `Espacio` | Siguiente sección; continúa en el siguiente archivo |
| `⇧Espacio` | Sección anterior |
| `↑` / `↓` | Desplazar el código |
| `N` | Dejar una nota en la sección actual |
| `J` / `K` | Siguiente / anterior nota abierta, también entre archivos |
| `↵` en una nota | Guardar |
| `⇧↵` en una nota | Insertar una nueva línea |
| `Esc` en una nota | Cancelar y descartar el borrador |
| `↑` / `↓`, `↵`, `Esc` en Notas | Elegir, abrir en el código y volver |
| `⌘C` en Notas | Copiar las notas abiertas como prompt |
| Mantener `⌥` | Ver la versión anterior completa; soltar para volver |
| `↵` en Inicio | Abrir el worktree principal |
| `⌘W` | Cerrar ventana |
| `⌘Q` | Salir |

El control de mapa está desactivado. Los archivos de más de 1 MB se leen sin
colores de sintaxis; los binarios se identifican sin intentar dibujar su contenido.


## Comparar con

Pulsa la placa **Sin commitear** o `⌘K` para elegir qué comparar con el worktree
abierto. El buscador filtra por rama, worktree, mensaje de commit o hash. `↑` y
`↓` recorren las opciones, `↵` confirma y `Esc` cierra el menú.

- **Sin commitear:** cambios staged, unstaged y archivos nuevos frente a `HEAD`.
- **Toda la rama frente a main:** todos los cambios desde el punto donde la rama
  se separó de la base, incluidos sus commits y lo que aún no está commiteado.
  La base puede ser otra rama, como `master`, según el repositorio. Esta opción
  se oculta si estás en la propia base, por ejemplo en `main`, o si no hay base.
- **Otra rama:** aparece al escribir; busca ramas locales y de `origin` tal como
  quedaron en el último fetch. Compara desde el punto común con la rama elegida
  hasta el contenido actual del worktree.
- **Un commit:** muestra lo que cambió desde ese commit hasta el contenido
  actual, incluidos archivos nuevos. El menú lista hasta 100 commits recientes;
  puedes encontrar uno anterior escribiendo su hash.
- **Otro worktree:** compara sus archivos actuales con los de esta ventana.
  El contenido anterior es el del otro worktree y el nuevo es el de este.

Las comparaciones siguen en vivo y `⌘R` conserva la elegida. Al comparar con otro
worktree se actualizan ambos lados. La placa muestra la comparación activa;
`×` o `⌘0` vuelve a sin commitear. Al abrir un worktree siempre se empieza en
sin commitear. Si desaparece la rama, el commit o el worktree comparado, Astreo
vuelve a sin commitear y muestra el motivo.

Pulsa la placa de la rama o `⌘⇧O` para ver los worktrees del repositorio y sus
cambios sin commitear. Elegir uno abre su propia ventana o enfoca la que ya tiene
abierta; la ventana actual conserva su comparación.

**También en…**, junto al archivo, señala otros worktrees donde ese archivo tiene
cambios sin commitear. Si hay uno, pulsarlo compara con él y conserva el archivo.
Si hay varios, abre el menú con el primer worktree resaltado. El worktree con el
que ya estás comparando queda fuera de esa lista.

## En vivo

Los cambios en disco y en git aparecen en el lateral, los contadores y `+N −N` en
unos dos segundos. Las filas existentes conservan su orden. La actualización
nunca mueve el scroll ni cambia el archivo abierto: su contenido se mantiene como
lo estabas leyendo hasta `⌘J` o hasta salir del archivo y volver. Un punto verde
señala archivos actualizados que aún no has abierto; la píldora «Ver lo nuevo ⌘J»
te lleva a ellos.

`V` guarda lo que viste. Si el archivo vuelve a cambiar, aparece «cambió» y al
abrirlo se muestra primero «solo lo nuevo», frente a la copia vista. `T` permite
alternar con el diff completo. Los archivos commiteados o revertidos permanecen
tenues como «ya sin cambios» hasta `⌘R` y dejan de contar en el progreso.

Las marcas y las copias de texto se guardan por worktree en
`~/Library/Application Support/Astreo/seen/` o
`~/Library/Application Support/Astreo Dev/seen/`. Nunca se escriben en el
repositorio. Al cargar Inicio se eliminan únicamente los datos de worktrees cuya
carpeta ya no existe.

## Notas

Pulsa `N` para escribir bajo la última línea cambiada de la sección actual, o haz
clic en el número de una línea. En archivos binarios, eliminados o que no se
pueden mostrar, la nota se refiere al archivo. `↵` guarda, `⇧↵` hace una nueva
línea y `Esc` descarta el borrador. Puedes cambiar de archivo sin perderlo;
solo hay un borrador a la vez.

El check resuelve una nota y **Reabrir** la devuelve a las abiertas. El icono de
nota permite editarla. En **más** puedes **Copiar nota** o **Borrar nota**; borrar
no pide confirmación y no tiene deshacer. `J` y `K` recorren las notas abiertas.
Si el código se mueve, la nota sigue su línea; si desaparece, muestra «la línea
cambió» y conserva el código que comentaste.

El botón de notas de la barra superior muestra cuántas siguen abiertas y abre
la página con todas las notas. **Copiar como prompt** (`⌘C`) copia las abiertas,
listas para el agente. **Guardar .md** abre el diálogo de guardado con el nombre
`notas-<rama>.md`, inicialmente en Descargas. `Esc` vuelve al código. Las notas
de archivos que salen del conjunto de cambios se conservan como «ya sin cambios».

Astreo mantiene `.astreo/review.md` siempre al día dentro del worktree, para que
el agente pueda leerlo. Solo contiene notas abiertas; al resolver o borrar la
última, desaparece el archivo y también `.astreo/` si queda vacío. Antes de
escribirlo por primera vez, Astreo añade `.astreo/` al `info/exclude` local del
repositorio, compartido por sus worktrees. Así no aparece en `git status` ni
se modifica el `.gitignore` del proyecto.

Las notas se guardan por worktree en
`~/Library/Application Support/Astreo/notes/` (o `Astreo Dev/notes/`). Sobreviven
al cierre de la app. Cuando Inicio detecta que la carpeta de un worktree ya no
existe, elimina sus notas junto con sus datos de visto. No se envía nada a la red.
