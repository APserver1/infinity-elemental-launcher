# Infinity Elemental Launcher

Launcher de escritorio (Tauri 2: Rust + interfaz web) para Windows y Linux.
El jugador inicia sesión con su cuenta de la web, y el launcher descarga,
verifica, descomprime y arranca la última versión publicada del juego.

La carpeta tiene un `.gdignore`, así que Godot no la importa.

## Estructura

```
launcher/
  src/                    Interfaz (HTML/CSS/JS sin bundler)
    assets/               Logo, fondo y fuente Nunito Sans del menú del juego
  src-tauri/
    src/config.rs         URL del backend y clave ANÓNIMA (pública)
    src/api.rs            Cliente REST de InsForge
    src/auth.rs           Login, refresh y llavero del sistema
    src/releases.rs       Consulta ie_releases / ie_release_assets
    src/games.rs          Descarga, SHA-256, extracción segura y ejecutable
    src/lib.rs            Comandos que llama la interfaz
    tauri.conf.json       Ventana, CSP e instaladores
```

## Seguridad

- **Solo se usa la clave anónima** (`anon_...`). La clave de administrador
  (`ik_...`) **nunca** debe ir en el launcher.
- Los permisos los imponen las políticas RLS que ya existen en InsForge:
  `ie_releases` / `ie_release_assets` solo devuelven versiones `published`, y
  `ie_profiles` solo deja leer el perfil propio.
- Login con `client_type=mobile`: el access token vive solo en memoria y el
  refresh token se guarda en el **llavero del sistema** (Credential Manager en
  Windows, Secret Service / GNOME Keyring en Linux), nunca en texto plano.
- La interfaz no puede pedir descargas de URLs arbitrarias: Rust vuelve a
  consultar el servidor y solo descarga de `https://insforge.cineasta.org/api/storage/`.
- Durante la descarga se comprueba el tamaño y se calcula el SHA-256. Si se añade
  una columna `sha256` a `ie_release_assets`, el launcher la verifica sola.
- La extracción rechaza rutas con `..` o absolutas (zip-slip).
- CSP estricta y permisos mínimos de ventana (`capabilities/default.json`).

## Dónde se instala el juego

`app_local_data_dir` del launcher:

- Linux: `~/.local/share/com.apgamestudios.infinityelemental.launcher/`
- Windows: `%LOCALAPPDATA%\com.apgamestudios.infinityelemental.launcher\`

Dentro: `games/<versión>/` (se guardan la actual y la anterior) e `installed.json`.
Las partidas guardadas siguen en el `user://` de Godot, así que no se tocan.

## Requisitos para compilar

Rust (estable) y la CLI de Tauri:

```bash
cargo install tauri-cli --version "^2" --locked
```

Linux (Ubuntu / Zorin):

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev
```

Windows: Microsoft C++ Build Tools y WebView2 (viene con Windows 10/11).

## Desarrollo y compilación

```bash
cd launcher/src-tauri
cargo tauri dev                 # abre el launcher en modo desarrollo
cargo tauri build               # Linux: genera .AppImage y .deb
```

El instalador de Windows (`.exe` NSIS) se compila en Windows con
`cargo tauri build`. También se puede hacer desde GitHub Actions con
`tauri-apps/tauri-action`, para Linux y Windows.

Los binarios quedan en `src-tauri/target/release/bundle/`.

> Nota: `src-tauri/target/` ocupa varios GB. Conviene excluirlo de la
> sincronización de Nextcloud o compilar con `CARGO_TARGET_DIR` fuera de la carpeta.

## Apodo y crash reports

Al pulsar **Jugar**, el launcher abre el juego así:

```
InfinityElemental -- --launcher-session-dir=<carpeta> --launcher-version=X --nickname=<apodo>
```

- `--nickname` es el apodo de `ie_profiles` (o el nombre visible si no hay apodo).
  En el juego lo lee `LaunchOptions.nickname()`. `MultiplayerManager` lo usa como
  nombre de jugador y el menú bloquea el campo de nombre.
- La salida completa del motor se guarda en `sessions/<id>/output.log`. Si hay un
  crash nativo, Godot escribe ahí la traza C++ y GDScript.
- `CrashReporter.gd` escribe `crash_session.txt` y `context.json` en esa carpeta.
  En un cierre normal borra `crash_session.txt`.
- Si el juego termina con error o deja `crash_session.txt`, el launcher se muestra,
  avisa al jugador y envía el informe a `ie_crash_reports`. El jugador puede añadir
  un comentario. Si no hay conexión, el informe queda en `report.json` y se envía la
  próxima vez que se abra el launcher.
- Si el launcher estaba cerrado cuando el juego se cerró mal, el informe se envía
  igualmente al volver a abrirlo (tipo `unclean_exit`).

La tabla y sus permisos están en `backend/009_crash_reports.sql`, en el repositorio de la web.

Para probar un crash: `IE_LAUNCHER_TEST_CRASH=1 cargo tauri dev` y pulsa Jugar.
El juego se cerrará a los pocos segundos con `OS.crash()`.

## Ajustes y skin del jugador

El botón **Ajustes** de la pantalla principal abre la sección **Jugador**: los
datos de la cuenta y el editor de skins (pensado para añadir más secciones de
ajustes en el futuro).

- La skin es un PNG de 64x64 con la plantilla de
  `res://textures/entidades/player_male.png`. Se guarda en la tabla
  `ie_player_skins` (`backend/010_player_skins.sql`, en el repositorio de la
  web), así que es la misma en la web y en el launcher.
- Desde el editor se puede ver en 360°, pintar (lápiz, borrador que devuelve la
  plantilla, cubeta, cuentagotas, también directamente sobre el modelo 3D),
  cargar un PNG, descargarlo (a la carpeta Descargas) o volver a la
  predeterminada.
- Al pulsar **Jugar**, el launcher descarga la skin de la cuenta a `skin.png`
  (carpeta de datos del launcher) y abre el juego con `--skin=<ruta>`. Sin
  conexión usa la última copia. Al cerrar sesión se borra la copia.
- El juego (`Player.gd`) la aplica al modelo del jugador y a las manos en
  primera persona. Si no es un PNG de 64x64, usa la predeterminada.

El editor es `src/skin/skin-studio.js` y la malla del jugador para el visor es
`src/skin/skin-model.js`. Ambos archivos son idénticos en la web
(`src/skin/`). Si cambia el modelo del jugador, regenera la malla para los dos
proyectos con:

```bash
Godot --headless --path . res://tools/export_skin_preview_mesh.tscn -- \
  "--out=<launcher>/src/skin/skin-model.js,<web>/src/skin/skin-model.js"
```

## Actualizaciones del launcher

El launcher se actualiza solo con `tauri-plugin-updater`:

1. Al abrirse, consulta
   `https://github.com/APserver1/infinity-elemental-launcher/releases/latest/download/latest.json`.
2. Si hay una versión mayor, muestra un aviso abajo a la derecha. El jugador
   pulsa **Actualizar**, y el launcher descarga el instalador, **comprueba su
   firma** con la clave pública de `tauri.conf.json`, lo instala y se reinicia.
3. Linux: solo se autoactualiza el **AppImage**. Si se instaló con el `.deb`,
   el aviso abre la página de descargas.

**Requisito:** el repositorio tiene que ser **público**, porque los launchers
descargan `latest.json` sin iniciar sesión en GitHub. El código solo contiene
la clave anónima, que ya es pública.

### Clave de firma

- Privada: `~/.tauri/infinity-launcher.key`, y su contraseña en
  `~/.tauri/infinity-launcher.key.password`. **No las subas a ningún repo** y
  haz una copia de seguridad: si se pierden, los launchers instalados ya no
  aceptarán actualizaciones.
- Pública: ya está en `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).
- En GitHub, en *Settings → Secrets and variables → Actions*, deben existir
  `TAURI_SIGNING_PRIVATE_KEY` (contenido del archivo `.key`) y
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

### Publicar una versión nueva del launcher

```bash
cd launcher
scripts/publicar_launcher.sh 0.2.0
```

El script cambia la versión, hace commit, crea la etiqueta `v0.2.0` y la sube.
GitHub Actions compila Windows y Linux, firma y crea un **borrador** de
Release. Cuando lo revises, pulsa *Publish release*: desde ese momento, los
launchers instalados verán el aviso de actualización.

Para compilar en local con artefactos de actualización:

```bash
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/infinity-launcher.key)"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat ~/.tauri/infinity-launcher.key.password)"
cargo tauri build
```

## Publicar una versión del juego

El launcher lee lo mismo que ya publica la web:

1. Fila en `ie_releases` con `status = 'published'` y `published_at`.
2. Una fila en `ie_release_assets` por plataforma, con `platform` igual a
   `Windows` o `Linux`, `url` del bucket `ie-builds`, `size` en bytes y un
   nombre que termine en `.zip`, `.tar.gz` o `.tgz`.

El launcher elige la versión publicada más reciente que tenga archivo para su sistema.
