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
