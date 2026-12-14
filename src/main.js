"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const appWindow = window.__TAURI__.window.getCurrentWindow();

const $ = (id) => document.getElementById(id);

const state = {
  info: null,
  user: null,
  installed: null,
  latest: null,
  offline: false,
  busy: false,
  running: false,
};

/* ---------------------------------------------------------------------------
   Estética: ruido de pixeles de MenuSurface.gd y backdrop del menú.
--------------------------------------------------------------------------- */

function mulberry32(seed) {
  return () => {
    seed |= 0; seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Mosaico con cuadros de 7–14 px alineados a 4 px, como MenuSurface._draw(). */
function noiseTile(areaPerPixel, alpha) {
  const size = 256;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d");
  const rand = mulberry32(8149);
  ctx.fillStyle = `rgba(138, 179, 194, ${alpha})`;
  const count = Math.round((size * size) / areaPerPixel);
  for (let i = 0; i < count; i++) {
    const s = 7 + Math.floor(rand() * 8);
    const x = Math.floor((rand() * size) / 4) * 4;
    const y = Math.floor((rand() * size) / 4) * 4;
    ctx.fillRect(x, y, s, s);
  }
  return `url(${canvas.toDataURL()})`;
}

function applySurfaceNoise() {
  const root = document.documentElement.style;
  root.setProperty("--noise-button", noiseTile(3000, 0.035));
  root.setProperty("--noise-panel", noiseTile(7600, 0.018));
}

/** Pixeles dispersos de menu_backdrop.gdshader, más densos a la izquierda. */
function drawBackdropPixels() {
  const canvas = document.querySelector(".pixels");
  const w = window.innerWidth, h = window.innerHeight;
  canvas.width = w; canvas.height = h;
  const ctx = canvas.getContext("2d");
  const cell = 20;
  const home = !document.body.classList.contains("login");
  for (let cy = 0; cy < Math.ceil(h / cell); cy++) {
    for (let cx = 0; cx < Math.ceil(w / cell); cx++) {
      const hash = (Math.sin(cx * 127.1 + cy * 311.7) * 43758.5453) % 1;
      if (Math.abs(hash) < 0.965) continue;
      const u = (cx * cell) / w;
      const left = 1 - Math.min(1, Math.max(0, (u - 0.12) / 0.52));
      const a = home ? 0.05 + left * 0.07 : 0.04;
      ctx.fillStyle = `rgba(110, 170, 205, ${a})`;
      ctx.fillRect(cx * cell, cy * cell, cell, cell);
    }
  }
}

/* ---------------------------------------------------------------------------
   Vistas
--------------------------------------------------------------------------- */

function showView(name) {
  for (const v of ["loading", "login", "home", "settings"]) $(`view-${v}`).hidden = v !== name;
  document.body.classList.toggle("login", name === "login");
  drawBackdropPixels();
}

function setStatus(text, isError = false) {
  const el = $("status");
  el.textContent = text || "";
  el.classList.toggle("error", isError);
}

function formatBytes(n) {
  if (!n) return "0 MB";
  const mb = n / (1024 * 1024);
  return mb >= 1024 ? `${(mb / 1024).toFixed(2)} GB` : `${mb.toFixed(1)} MB`;
}

function formatDate(iso) {
  if (!iso) return "";
  try {
    return new Intl.DateTimeFormat("es", { day: "numeric", month: "long", year: "numeric" }).format(new Date(iso));
  } catch { return ""; }
}

function isAuthError(err) {
  return String(err).startsWith("AUTH:");
}
function cleanError(err) {
  return String(err).replace(/^AUTH:/, "");
}

/* ---------------------------------------------------------------------------
   Cuenta
--------------------------------------------------------------------------- */

function renderUser() {
  const u = state.user;
  const name = u?.display_name || u?.nickname || (u?.email ? u.email.split("@")[0] : "Jugador");
  $("account-name").textContent = name;
  $("account-mail").textContent = state.offline ? "Sin conexión · modo local" : (u?.email || "");
  const avatar = $("avatar");
  const trusted = u?.avatar_url && u.avatar_url.startsWith("https://insforge.cineasta.org/");
  avatar.style.backgroundImage = trusted ? `url("${encodeURI(u.avatar_url)}")` : "";
  avatar.textContent = trusted ? "" : name.charAt(0).toUpperCase();
}

async function login(event) {
  event.preventDefault();
  const email = $("login-email").value;
  const password = $("login-password").value;
  const submit = $("login-submit");
  $("login-error").textContent = "";
  submit.disabled = true;
  submit.textContent = "Entrando…";
  try {
    state.user = await invoke("auth_login", { email, password });
    state.offline = false;
    $("login-password").value = "";
    await enterHome();
  } catch (err) {
    $("login-error").textContent = cleanError(err);
  } finally {
    submit.disabled = false;
    submit.textContent = "Entrar";
  }
}

async function logout() {
  if (state.busy) return;
  skinStudio?.destroy();
  skinStudio = null;
  await invoke("auth_logout").catch(() => {});
  state.user = null;
  state.latest = null;
  showView("login");
  $("login-email").focus();
}

/* ---------------------------------------------------------------------------
   Versiones
--------------------------------------------------------------------------- */

/** Convierte el registro de cambios (texto plano) en nodos DOM, sin innerHTML. */
function renderNotes(release) {
  const body = $("notes-body");
  body.replaceChildren();
  if (!release) {
    $("notes-title").textContent = state.offline ? "Sin conexión" : "Sin versiones";
    $("notes-meta").textContent = state.offline
      ? "Conéctate a internet para ver las novedades."
      : "Todavía no hay versiones publicadas para tu sistema.";
    return;
  }
  $("notes-tag").textContent = `Versión ${release.version}`;
  $("notes-title").textContent = release.title;
  $("notes-meta").textContent = formatDate(release.published_at);

  if (release.cover_url && release.cover_url.startsWith("https://insforge.cineasta.org/")) {
    const img = document.createElement("img");
    img.className = "cover";
    img.alt = "";
    img.src = release.cover_url;
    img.onerror = () => img.remove();
    body.append(img);
  }
  if (release.summary) {
    const p = document.createElement("p");
    p.className = "summary";
    p.textContent = release.summary;
    body.append(p);
  }

  const lines = (release.content || "").split(/\r?\n/).map((l) => l.trim());
  let list = null;
  lines.forEach((line, i) => {
    if (!line || /^INFINITY ELEMENTAL$/i.test(line) || /^REGISTRO DE CAMBIOS/i.test(line)) {
      list = null;
      return;
    }
    if (/^[-•*]\s+/.test(line)) {
      if (!list) { list = document.createElement("ul"); body.append(list); }
      const li = document.createElement("li");
      li.textContent = line.replace(/^[-•*]\s+/, "");
      list.append(li);
      return;
    }
    list = null;
    const letters = line.replace(/[^A-Za-zÁÉÍÓÚÑÜáéíóúñü]/g, "");
    const next = lines.slice(i + 1).find((l) => l) || "";
    let el;
    if (letters.length > 2 && letters === letters.toUpperCase()) {
      el = document.createElement("h3");
    } else if (line.length < 60 && !/[.:]$/.test(line) && /^[-•*]\s+/.test(next)) {
      el = document.createElement("h4");
    } else {
      el = document.createElement("p");
    }
    el.textContent = line;
    body.append(el);
  });
  body.scrollTop = 0;
}

function updatePlayButton() {
  const btn = $("play-btn");
  const { installed, latest, offline, busy } = state;
  const platform = state.info?.platform || "";
  btn.classList.remove("update", "running");
  btn.disabled = busy || state.running;

  if (state.running) {
    $("play-label").textContent = "EN JUEGO";
    $("play-sub").textContent = installed ? `${installed.version} · ${platform}` : "";
    btn.classList.add("running");
  } else if (busy) {
    $("play-label").textContent = "INSTALANDO";
    $("play-sub").textContent = latest ? `${latest.release.version} · ${platform}` : "";
  } else if (!installed && !latest) {
    $("play-label").textContent = "JUGAR";
    $("play-sub").textContent = offline ? "Necesitas conexión para instalar" : "No disponible para tu sistema";
    btn.disabled = true;
  } else if (!installed) {
    $("play-label").textContent = "INSTALAR";
    $("play-sub").textContent = `${latest.release.version} · ${formatBytes(latest.asset.size)}`;
    btn.classList.add("update");
  } else if (latest && latest.release.version !== installed.version) {
    $("play-label").textContent = "ACTUALIZAR";
    $("play-sub").textContent = `${installed.version} → ${latest.release.version} · ${formatBytes(latest.asset.size)}`;
    btn.classList.add("update");
  } else {
    $("play-label").textContent = "JUGAR";
    $("play-sub").textContent = `${installed.version} · ${platform}`;
  }

  $("footer-installed").textContent = installed
    ? `Instalada: ${installed.version} · ${platform}`
    : `Sin instalar · ${platform}`;
}

async function refreshVersions() {
  state.installed = await invoke("get_installed").catch(() => null);
  if (!state.offline) {
    try {
      state.latest = await invoke("fetch_latest");
      setStatus("");
    } catch (err) {
      if (isAuthError(err)) return sessionExpired();
      state.latest = null;
      setStatus(cleanError(err), true);
    }
  }
  renderNotes(state.latest?.release || null);
  updatePlayButton();
}

function sessionExpired() {
  state.user = null;
  showView("login");
  $("login-error").textContent = "Tu sesión ha caducado. Inicia sesión de nuevo.";
}

/* ---------------------------------------------------------------------------
   Instalar / jugar
--------------------------------------------------------------------------- */

const stageText = {
  download: "Descargando",
  verify: "Verificando archivo",
  extract: "Descomprimiendo",
  done: "Listo",
};

function onProgress({ stage, done, total }) {
  const box = $("progress");
  const fill = $("progress-fill");
  box.hidden = false;
  const known = total > 0;
  box.classList.toggle("indeterminate", !known || stage === "verify");
  const pct = known ? Math.min(100, (done / total) * 100) : 0;
  fill.style.width = `${pct}%`;
  $("cancel-btn").hidden = stage !== "download";
  let text = stageText[stage] || "";
  if (stage === "download" && known) text += ` · ${formatBytes(done)} de ${formatBytes(total)} (${pct.toFixed(0)}%)`;
  else if (stage === "extract" && known) text += ` · ${pct.toFixed(0)}%`;
  $("progress-text").textContent = text;
}

async function installAndPlay() {
  state.busy = true;
  updatePlayButton();
  setStatus("");
  onProgress({ stage: "download", done: 0, total: state.latest?.asset.size || 0 });
  try {
    state.installed = await invoke("install_latest");
    $("progress").hidden = true;
    state.busy = false;
    updatePlayButton();
    await play();
  } catch (err) {
    $("progress").hidden = true;
    state.busy = false;
    if (isAuthError(err)) return sessionExpired();
    setStatus(cleanError(err), true);
    updatePlayButton();
  }
}

async function play() {
  try {
    // Actualiza la copia local de la skin por si cambió en la web. Sin conexión
    // se usa la última guardada.
    if (!state.offline) await invoke("get_skin").catch(() => null);
    await invoke("launch_game");
    state.running = true;
    updatePlayButton();
    setStatus(`Infinity Elemental ${state.installed?.version ?? ""} se está iniciando…`);
    setTimeout(() => appWindow.minimize(), 1200);
  } catch (err) {
    setStatus(cleanError(err), true);
  }
}

function onPlayClick() {
  if (state.busy || state.running) return;
  const { installed, latest } = state;
  if (!installed || (latest && latest.release.version !== installed.version)) installAndPlay();
  else play();
}

/* ---------------------------------------------------------------------------
   Ajustes -> Jugador (skin)
--------------------------------------------------------------------------- */

let skinStudio = null;
let skinBusy = false;

function setSkinStatus(text, isError = false) {
  const el = $("skin-status");
  el.textContent = text || "";
  el.classList.toggle("error", isError);
}

function renderSettingsAccount() {
  const u = state.user;
  const name = u?.display_name || u?.nickname || (u?.email ? u.email.split("@")[0] : "Jugador");
  $("settings-name").textContent = name;
  $("settings-nick").textContent = u?.nickname ? `Apodo en el juego: ${u.nickname}` : "Sin apodo en el juego";
  $("settings-mail").textContent = state.offline ? "Sin conexión · modo local" : (u?.email || "");
  const avatar = $("settings-avatar");
  const trusted = u?.avatar_url && u.avatar_url.startsWith("https://insforge.cineasta.org/");
  avatar.style.backgroundImage = trusted ? `url("${encodeURI(u.avatar_url)}")` : "";
  avatar.textContent = trusted ? "" : name.charAt(0).toUpperCase();
}

function updateSkinButtons() {
  const dirty = skinStudio?.isDirty() ?? false;
  $("skin-save").disabled = skinBusy || state.offline || !dirty;
  $("skin-default").disabled = skinBusy || state.offline;
}

async function openSettings() {
  if (state.busy) return;
  renderSettingsAccount();
  showView("settings");
  if (!skinStudio) {
    try {
      skinStudio = new window.SkinStudio($("skin-studio"), {
        templateUrl: "skin/plantilla.png",
        downloadName: `skin_${state.user?.nickname || "jugador"}.png`,
        onChange: updateSkinButtons,
        onDownload: async (pngBase64, fileName) => {
          try {
            const path = await invoke("export_skin", { pngBase64, fileName });
            setSkinStatus(`Skin descargada en ${path}`);
          } catch (err) {
            setSkinStatus(cleanError(err), true);
          }
        },
      });
      await skinStudio.ready;
    } catch (err) {
      setSkinStatus(`No se pudo abrir el editor de skins: ${err.message || err}`, true);
      return;
    }
  }
  updateSkinButtons();
  if (state.offline) {
    setSkinStatus("Sin conexión: puedes editar y descargar, pero no guardar en tu cuenta.", true);
    return;
  }
  if (skinStudio.isDirty()) return;
  setSkinStatus("Cargando tu skin…");
  try {
    const skin = await invoke("get_skin");
    if (skin) {
      await skinStudio.loadBase64(skin.png_base64);
      setSkinStatus(skin.updated_at ? `Skin de tu cuenta · guardada el ${formatDate(skin.updated_at)}.` : "Skin de tu cuenta.");
    } else {
      skinStudio.resetToTemplate(false);
      setSkinStatus("Usas la skin predeterminada. Edítala o carga un PNG de 64×64.");
    }
  } catch (err) {
    if (isAuthError(err)) return sessionExpired();
    setSkinStatus(cleanError(err), true);
  }
  updateSkinButtons();
}

function closeSettings() {
  if (skinStudio?.isDirty() && !window.confirm("Tienes cambios en la skin sin guardar. ¿Salir de todas formas?")) return;
  if (skinStudio?.isDirty()) {
    // Se descartan: al volver se recarga la skin guardada.
    skinStudio.markSaved();
  }
  showView("home");
}

async function saveSkin() {
  if (!skinStudio || skinBusy) return;
  skinBusy = true;
  updateSkinButtons();
  setSkinStatus("Guardando…");
  try {
    await invoke("save_skin", { pngBase64: skinStudio.toBase64() });
    skinStudio.markSaved();
    setSkinStatus("Skin guardada. Se usará la próxima vez que inicies el juego.");
  } catch (err) {
    if (isAuthError(err)) return sessionExpired();
    setSkinStatus(cleanError(err), true);
  } finally {
    skinBusy = false;
    updateSkinButtons();
  }
}

async function useDefaultSkin() {
  if (!skinStudio || skinBusy) return;
  if (!window.confirm("Se borrará la skin de tu cuenta y volverás a la predeterminada. ¿Continuar?")) return;
  skinBusy = true;
  updateSkinButtons();
  try {
    await invoke("delete_skin");
    skinStudio.resetToTemplate(false);
    skinStudio.markSaved();
    setSkinStatus("Volviste a la skin predeterminada.");
  } catch (err) {
    if (isAuthError(err)) return sessionExpired();
    setSkinStatus(cleanError(err), true);
  } finally {
    skinBusy = false;
    updateSkinButtons();
  }
}

/* ---------------------------------------------------------------------------
   Arranque
--------------------------------------------------------------------------- */

async function enterHome() {
  renderUser();
  showView("home");
  state.running = await invoke("game_running").catch(() => false);
  await refreshVersions();
  sendPendingReports();
}

/* ---------------------------------------------------------------------------
   Cierres inesperados del juego
--------------------------------------------------------------------------- */

let crashReportId = null;

const crashTexts = {
  sending: "Estamos enviando los datos de lo ocurrido al equipo de desarrollo…",
  sent: "Enviamos los datos al equipo de desarrollo para que no vuelva a suceder. <strong>¡Gracias por tu paciencia!</strong>",
  queued: "Ahora mismo no se pudo enviar el informe. Lo guardamos y se enviará automáticamente la próxima vez que abras el launcher.",
  dropped: "No se pudo enviar el informe al equipo de desarrollo.",
};

function onGameCrashed(ev) {
  state.running = false;
  updatePlayButton();
  const modal = $("crash-modal");
  if (modal.hidden) {
    $("crash-comment").value = "";
    $("crash-error").textContent = "";
    $("crash-send-comment").disabled = false;
    $("crash-send-comment").textContent = "Enviar comentario";
  }
  modal.hidden = false;
  // Los textos son fijos (no vienen del servidor), así que innerHTML es seguro aquí.
  $("crash-text").innerHTML = crashTexts[ev.status] || crashTexts.sending;
  $("crash-summary").textContent = [ev.exit_info && `Salida: ${ev.exit_info}`, ev.summary, ev.message]
    .filter(Boolean).join("\n");
  crashReportId = ev.status === "sent" ? ev.report_id : null;
  const canComment = Boolean(crashReportId);
  $("crash-comment-field").hidden = !canComment;
  $("crash-send-comment").hidden = !canComment;
}

async function sendCrashComment() {
  const comment = $("crash-comment").value.trim();
  if (!crashReportId || !comment) return;
  const btn = $("crash-send-comment");
  btn.disabled = true;
  btn.textContent = "Enviando…";
  $("crash-error").textContent = "";
  try {
    await invoke("send_crash_comment", { id: crashReportId, comment });
    btn.textContent = "¡Enviado!";
    $("crash-comment").disabled = true;
  } catch (err) {
    btn.disabled = false;
    btn.textContent = "Enviar comentario";
    $("crash-error").textContent = cleanError(err);
  }
}

function closeCrashModal() {
  $("crash-modal").hidden = true;
  $("crash-comment").disabled = false;
}

async function sendPendingReports() {
  if (state.offline) return;
  const r = await invoke("process_pending_reports").catch(() => null);
  if (r?.sent) {
    setStatus(r.sent === 1
      ? "Se envió al equipo de desarrollo un informe de un cierre inesperado anterior."
      : `Se enviaron ${r.sent} informes de cierres inesperados anteriores.`);
  }
}

/* ---------------------------------------------------------------------------
   Actualizaciones del launcher
--------------------------------------------------------------------------- */

let launcherUpdate = null;

async function checkLauncherUpdate() {
  launcherUpdate = await invoke("check_launcher_update").catch(() => null);
  if (!launcherUpdate) return;
  $("lu-title").textContent = `Launcher ${launcherUpdate.version} disponible`;
  $("lu-sub").textContent = launcherUpdate.manual
    ? "Descárgalo desde la página del launcher."
    : `Tienes la ${launcherUpdate.current}. Se reiniciará al terminar.`;
  $("lu-btn").textContent = launcherUpdate.manual ? "Descargar" : "Actualizar";
  $("launcher-update").hidden = false;
}

async function installLauncherUpdate() {
  if (!launcherUpdate) return;
  if (launcherUpdate.manual) return invoke("open_launcher_releases");
  if (state.busy) {
    $("lu-sub").textContent = "Espera a que termine la descarga del juego.";
    return;
  }
  $("lu-btn").disabled = true;
  $("lu-dismiss").hidden = true;
  $("lu-sub").textContent = "Descargando…";
  try {
    await invoke("install_launcher_update"); // reinicia el launcher al terminar
  } catch (err) {
    $("lu-sub").textContent = cleanError(err);
    $("lu-btn").disabled = false;
    $("lu-dismiss").hidden = false;
  }
}

listen("launcher-update-progress", ({ payload }) => {
  if (payload.total > 0) {
    $("lu-sub").textContent = `Descargando… ${Math.min(100, (payload.done / payload.total) * 100).toFixed(0)}%`;
  }
});

async function boot() {
  applySurfaceNoise();
  showView("loading");
  state.info = await invoke("app_info");
  $("footer-launcher").textContent = `Launcher v${state.info.launcher_version}`;
  checkLauncherUpdate();

  const result = await invoke("auth_restore").catch(() => ({ status: "anonymous" }));
  if (result.status === "ok") {
    state.user = result.user;
    state.offline = false;
    await enterHome();
  } else if (result.status === "offline") {
    state.user = null;
    state.offline = true;
    await enterHome();
    setStatus("Sin conexión: puedes jugar la versión instalada.");
  } else {
    showView("login");
    $("login-email").focus();
  }
}

listen("install-progress", (e) => onProgress(e.payload));
listen("game-crashed", (e) => onGameCrashed(e.payload));
listen("game-exited", () => {
  state.running = false;
  setStatus("");
  updatePlayButton();
});
$("crash-close").addEventListener("click", closeCrashModal);
$("crash-send-comment").addEventListener("click", sendCrashComment);
$("crash-replay").addEventListener("click", () => {
  closeCrashModal();
  onPlayClick();
});

$("win-min").addEventListener("click", () => appWindow.minimize());
$("win-close").addEventListener("click", () => appWindow.close());
document.querySelector(".titlebar").addEventListener("dblclick", (e) => {
  if (!e.target.closest(".titlebar-buttons")) appWindow.toggleMaximize();
});

$("login-form").addEventListener("submit", login);
$("signup-link").addEventListener("click", (e) => { e.preventDefault(); invoke("open_website", { path: "" }); });
$("logout-btn").addEventListener("click", logout);
$("play-btn").addEventListener("click", onPlayClick);
$("cancel-btn").addEventListener("click", () => invoke("cancel_install"));
$("folder-btn").addEventListener("click", () => invoke("open_game_folder").catch((e) => setStatus(cleanError(e), true)));
$("lu-btn").addEventListener("click", installLauncherUpdate);
$("lu-dismiss").addEventListener("click", () => { $("launcher-update").hidden = true; });
$("web-btn").addEventListener("click", () => invoke("open_website", { path: "" }));
$("settings-btn").addEventListener("click", openSettings);
$("settings-back").addEventListener("click", closeSettings);
$("skin-save").addEventListener("click", saveSkin);
$("skin-default").addEventListener("click", useDefaultSkin);

// Vuelve a comprobar actualizaciones al recuperar el foco (máx. una vez por minuto).
let lastCheck = Date.now();
window.addEventListener("focus", () => {
  if (state.user && !state.busy && !state.offline && Date.now() - lastCheck > 60_000) {
    lastCheck = Date.now();
    refreshVersions();
  }
});

let resizeTimer;
window.addEventListener("resize", () => {
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(drawBackdropPixels, 120);
});

document.addEventListener("contextmenu", (e) => {
  if (!e.target.closest("input, .notes-body, .ss-root")) e.preventDefault();
});

boot();
