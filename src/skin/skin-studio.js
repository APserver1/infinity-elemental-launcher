/*
 * Editor de skins de Infinity Elemental.
 *
 * El mismo archivo lo usan el launcher (src/skin/) y la web (src/skin/). No
 * depende de ninguna librería: un visor WebGL de la malla del jugador
 * (window.SKIN_MODEL, exportada desde el juego con UV exactas) y un lienzo 2D
 * de la textura de 64x64.
 *
 *   const studio = new SkinStudio(elemento, { templateUrl, onChange });
 *   await studio.ready;
 *   await studio.loadBase64(png)   // skin guardada en la cuenta
 *   studio.toBase64()              // PNG listo para guardar
 *   options.onDownload(b64, name)  // opcional: guardar el PNG sin el navegador
 *
 * Si cambias este archivo, copia el mismo contenido en el otro proyecto.
 */
(function () {
  "use strict";

  const SIZE = 64;
  const ZOOM = 6; // píxeles de pantalla por píxel de la textura en el lienzo 2D
  const MAX_UNDO = 60;
  const PALETTE = [
    "#1b1b1f", "#ffffff", "#7d4a2b", "#c68863", "#f2c7a1", "#e8b04a",
    "#d94141", "#e9842d", "#f3d34a", "#5fae4c", "#2f7f6b", "#3d8fd6",
    "#3c4fb5", "#8a4cc2", "#d36fae", "#8b9293",
  ];

  const STYLE = `
.ss-root{--ss-accent:var(--skin-accent,#8ee2f5);--ss-panel:var(--skin-panel,rgba(18,22,26,.92));--ss-edge:var(--skin-edge,#62696c);--ss-text:var(--skin-text,#f4f0df);--ss-muted:var(--skin-muted,#9aa3a7);
 display:flex;flex-wrap:wrap;gap:16px;align-items:flex-start;color:var(--ss-text);font:inherit;user-select:none;-webkit-user-select:none}
.ss-viewer{position:relative;flex:0 0 auto;width:270px;height:420px;border:1px solid var(--ss-edge);background:radial-gradient(circle at 50% 40%,rgba(120,170,200,.22),rgba(0,0,0,.35));border-radius:6px;overflow:hidden}
.ss-viewer canvas{display:block;width:100%;height:100%;cursor:grab;touch-action:none}
.ss-viewer.ss-painting canvas{cursor:crosshair}
.ss-viewer canvas.ss-dragging{cursor:grabbing}
.ss-viewer-bar{position:absolute;left:8px;right:8px;bottom:8px;display:flex;gap:6px;justify-content:center}
.ss-hint{position:absolute;left:0;right:0;top:8px;text-align:center;font-size:12px;color:var(--ss-muted);pointer-events:none}
.ss-side{display:flex;flex-direction:column;gap:10px;flex:1 1 384px;min-width:0}
.ss-sheet{position:relative;width:${SIZE * ZOOM}px;height:${SIZE * ZOOM}px;max-width:100%;border:1px solid var(--ss-edge);border-radius:6px;overflow:hidden;
 background-color:#3a3f44;background-image:linear-gradient(45deg,#2d3135 25%,transparent 25%,transparent 75%,#2d3135 75%),linear-gradient(45deg,#2d3135 25%,transparent 25%,transparent 75%,#2d3135 75%);background-size:16px 16px;background-position:0 0,8px 8px}
.ss-sheet canvas{position:absolute;inset:0;width:100%;height:100%;image-rendering:pixelated;touch-action:none;cursor:crosshair}
.ss-tools,.ss-file{display:flex;flex-wrap:wrap;gap:6px;align-items:center}
.ss-btn{display:inline-flex;align-items:center;gap:5px;padding:6px 8px;border:1px solid var(--ss-edge);border-radius:5px;background:var(--ss-panel);color:var(--ss-text);font:inherit;font-size:13px;cursor:pointer;line-height:1.2}
.ss-btn:hover{border-color:var(--ss-accent)}
.ss-btn[aria-pressed="true"]{border-color:var(--ss-accent);box-shadow:inset 0 0 0 1px var(--ss-accent);color:var(--ss-accent)}
.ss-btn:disabled{opacity:.45;cursor:default}
.ss-btn svg{width:15px;height:15px;fill:currentColor}
.ss-color{width:38px;height:32px;padding:0;border:1px solid var(--ss-edge);border-radius:5px;background:none;cursor:pointer}
.ss-palette{display:grid;grid-template-columns:repeat(16,1fr);gap:3px;max-width:${SIZE * ZOOM}px}
.ss-swatch{aspect-ratio:1;border:1px solid rgba(0,0,0,.5);border-radius:3px;cursor:pointer;padding:0}
.ss-swatch:hover{outline:2px solid var(--ss-accent)}
.ss-status{min-height:1.2em;font-size:13px;color:var(--ss-muted)}
.ss-status.ss-error{color:var(--skin-error,#ffb5b5)}
.ss-sep{width:1px;align-self:stretch;background:var(--ss-edge);margin:0 2px}
`;

  const ICONS = {
    pencil: "M3 17.25V21h3.75L17.8 9.94l-3.75-3.75zM20.7 7.04a1 1 0 0 0 0-1.41l-2.33-2.33a1 1 0 0 0-1.41 0l-1.84 1.83 3.75 3.75z",
    eraser: "M16.24 3.56 21.19 8.5a1.5 1.5 0 0 1 0 2.12L12 19.8H20v2H7.5l-4.7-4.7a1.5 1.5 0 0 1 0-2.12L14.12 3.56a1.5 1.5 0 0 1 2.12 0zM5 16.04 7.76 18.8h1.42l3.54-3.54-4.95-4.95z",
    fill: "M19 11.5s-2 2.17-2 3.5a2 2 0 0 0 4 0c0-1.33-2-3.5-2-3.5zM5.21 10 10 5.21 14.79 10zm11.35-1.06L7.62 0 6.21 1.41l2.38 2.38-5.15 5.15a1.49 1.49 0 0 0 0 2.12l5.5 5.5a1.5 1.5 0 0 0 2.12 0l5.5-5.5a1.49 1.49 0 0 0 0-2.12z",
    picker: "M20.71 5.63 18.37 3.3a1 1 0 0 0-1.41 0l-3.12 3.12-1.93-1.91-1.41 1.41 1.42 1.42L3 16.25V21h4.75l8.92-8.92 1.42 1.42 1.41-1.41-1.92-1.92 3.12-3.12a1 1 0 0 0 .01-1.42zM6.92 19 5 17.08l8.06-8.06 1.92 1.92z",
    undo: "M12.5 8c-2.65 0-5.05.99-6.9 2.6L2 7v9h9l-3.62-3.62A7.95 7.95 0 0 1 12.5 10.5c3.54 0 6.55 2.31 7.6 5.5l2.37-.78A10.5 10.5 0 0 0 12.5 8z",
    redo: "M18.4 10.6A10.46 10.46 0 0 0 11.5 8 10.5 10.5 0 0 0 1.53 15.22l2.37.78A8 8 0 0 1 11.5 10.5c1.96 0 3.73.72 5.12 1.88L13 16h9V7z",
    rotate: "M12 6V3L8 7l4 4V8a6 6 0 1 1-6 6H4a8 8 0 1 0 8-8z",
    brush: "M7 14c-1.66 0-3 1.34-3 3 0 1.31-1.16 2-2 2 .92 1.22 2.49 2 4 2a4 4 0 0 0 4-4c0-1.66-1.34-3-3-3zm13.71-9.37-1.34-1.34a1 1 0 0 0-1.41 0L9 12.25 11.75 15l8.96-8.96a1 1 0 0 0 0-1.41z",
    upload: "M9 16h6v-6h4l-7-7-7 7h4zm-4 2h14v2H5z",
    download: "M19 9h-4V3H9v6H5l7 7zM5 18v2h14v-2z",
    reset: "M17.65 6.35A7.96 7.96 0 0 0 12 4a8 8 0 1 0 7.73 10h-2.08A6 6 0 1 1 12 6c1.66 0 3.14.69 4.22 1.78L13 11h7V4z",
  };

  function icon(name) {
    return `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${ICONS[name]}"/></svg>`;
  }

  function injectStyle() {
    if (document.getElementById("skin-studio-style")) return;
    const style = document.createElement("style");
    style.id = "skin-studio-style";
    style.textContent = STYLE;
    document.head.append(style);
  }

  function loadImage(src) {
    return new Promise((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error("No se pudo leer la imagen."));
      img.src = src;
    });
  }

  function hexToRgba(hex) {
    const n = parseInt(hex.slice(1), 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 255];
  }

  function rgbaToHex(r, g, b) {
    return "#" + [r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("");
  }

  /* ---------------- Matrices 4x4 (columna mayor, como WebGL) ---------------- */
  function perspective(fovy, aspect, near, far) {
    const f = 1 / Math.tan(fovy / 2), nf = 1 / (near - far);
    return [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) * nf, -1, 0, 0, 2 * far * near * nf, 0];
  }
  function multiply(a, b) {
    const o = new Array(16);
    for (let c = 0; c < 4; c++)
      for (let r = 0; r < 4; r++) {
        let s = 0;
        for (let k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
        o[c * 4 + r] = s;
      }
    return o;
  }
  function translation(x, y, z) {
    return [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1];
  }
  function rotationX(a) {
    const c = Math.cos(a), s = Math.sin(a);
    return [1, 0, 0, 0, 0, c, s, 0, 0, -s, c, 0, 0, 0, 0, 1];
  }
  function rotationY(a) {
    const c = Math.cos(a), s = Math.sin(a);
    return [c, 0, -s, 0, 0, 1, 0, 0, s, 0, c, 0, 0, 0, 0, 1];
  }
  function invert(m) {
    const inv = new Array(16);
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    det = det ? 1 / det : 0;
    return inv.map((v) => v * det);
  }
  function transformPoint(m, x, y, z, w) {
    return [
      m[0] * x + m[4] * y + m[8] * z + m[12] * w,
      m[1] * x + m[5] * y + m[9] * z + m[13] * w,
      m[2] * x + m[6] * y + m[10] * z + m[14] * w,
      m[3] * x + m[7] * y + m[11] * z + m[15] * w,
    ];
  }

  /* ---------------- Malla: triángulos planos con sombreado por cara ---------------- */
  function buildMesh(model) {
    const P = model.positions, U = model.uvs, I = model.indices;
    const tris = [];
    const pos = [], uv = [], shade = [];
    let minY = Infinity, maxY = -Infinity;
    for (let i = 1; i < P.length; i += 3) {
      minY = Math.min(minY, P[i]);
      maxY = Math.max(maxY, P[i]);
    }
    for (let t = 0; t < I.length; t += 3) {
      const a = I[t], b = I[t + 1], c = I[t + 2];
      const pa = [P[a * 3], P[a * 3 + 1], P[a * 3 + 2]];
      const pb = [P[b * 3], P[b * 3 + 1], P[b * 3 + 2]];
      const pc = [P[c * 3], P[c * 3 + 1], P[c * 3 + 2]];
      const e1 = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
      const e2 = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
      const n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
      const len = Math.hypot(n[0], n[1], n[2]) || 1;
      // Luz fija desde arriba y delante; la cara de atrás también se ve iluminada.
      const light = Math.abs(n[0] * 0.35 + n[1] * 0.8 + n[2] * 0.5) / len;
      const s = 0.62 + 0.38 * light;
      const ua = [U[a * 2], U[a * 2 + 1]], ub = [U[b * 2], U[b * 2 + 1]], uc = [U[c * 2], U[c * 2 + 1]];
      tris.push({ pa, pb, pc, ua, ub, uc });
      for (const [p, q] of [[pa, ua], [pb, ub], [pc, uc]]) {
        pos.push(p[0], p[1], p[2]);
        uv.push(q[0], q[1]);
        shade.push(s);
      }
    }
    return { tris, pos: new Float32Array(pos), uv: new Float32Array(uv), shade: new Float32Array(shade), count: pos.length / 3, centerY: (minY + maxY) / 2, height: maxY - minY };
  }

  /* Píxeles de la textura que usa algún triángulo (los demás se oscurecen). */
  function coverageMask(tris) {
    const mask = new Uint8Array(SIZE * SIZE);
    const inside = (px, py, a, b, c) => {
      const d1 = (px - b[0]) * (a[1] - b[1]) - (a[0] - b[0]) * (py - b[1]);
      const d2 = (px - c[0]) * (b[1] - c[1]) - (b[0] - c[0]) * (py - c[1]);
      const d3 = (px - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (py - a[1]);
      return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
    };
    for (const t of tris) {
      const a = [t.ua[0] * SIZE, t.ua[1] * SIZE], b = [t.ub[0] * SIZE, t.ub[1] * SIZE], c = [t.uc[0] * SIZE, t.uc[1] * SIZE];
      const x0 = Math.max(0, Math.floor(Math.min(a[0], b[0], c[0]))), x1 = Math.min(SIZE - 1, Math.ceil(Math.max(a[0], b[0], c[0])));
      const y0 = Math.max(0, Math.floor(Math.min(a[1], b[1], c[1]))), y1 = Math.min(SIZE - 1, Math.ceil(Math.max(a[1], b[1], c[1])));
      for (let y = y0; y <= y1; y++)
        for (let x = x0; x <= x1; x++) if (inside(x + 0.5, y + 0.5, a, b, c)) mask[y * SIZE + x] = 1;
    }
    return mask;
  }

  class SkinStudio {
    constructor(root, options = {}) {
      if (!window.SKIN_MODEL) throw new Error("Falta skin-model.js");
      injectStyle();
      this.root = root;
      this.options = options;
      this.templateUrl = options.templateUrl;
      this.tool = "pencil";
      this.color = "#3d8fd6";
      this.paint3d = false;
      this.autoRotate = true;
      this.yaw = Math.PI - 0.5; // el modelo mira hacia -Z: se empieza viendo su frente
      this.pitch = 0.12;
      this.distance = 4.5;
      this.undoStack = [];
      this.redoStack = [];
      this.dirty = false;
      this.hover = null;
      this.mesh = buildMesh(window.SKIN_MODEL);
      this.mask = coverageMask(this.mesh.tris);
      // Encuadre: el modelo entero cabe en la vista con un pequeño margen.
      this.fitDistance = (this.mesh.height * 0.62) / Math.tan((30 * Math.PI) / 360) + 0.4;
      this.distance = this.fitDistance;

      this.texture = document.createElement("canvas");
      this.texture.width = this.texture.height = SIZE;
      this.tctx = this.texture.getContext("2d", { willReadFrequently: true });
      this.templateData = null;

      this._buildDom();
      this._initGl();
      this._bindEvents();
      this.ready = this._loadTemplate().then(() => this.resetToTemplate(false));
      this._frame = requestAnimationFrame((t) => this._tick(t));
    }

    /* ---------------- API pública ---------------- */

    async loadBase64(base64) {
      await this.ready;
      await this._loadSrc("data:image/png;base64," + base64, false);
      this.undoStack = [];
      this.redoStack = [];
      this._setDirty(false);
    }

    async loadFile(file) {
      if (!file) return;
      if (file.size > 512 * 1024) throw new Error("La imagen es demasiado grande. Usa un PNG de 64×64.");
      const url = URL.createObjectURL(file);
      try {
        await this._loadSrc(url, true);
      } finally {
        URL.revokeObjectURL(url);
      }
    }

    resetToTemplate(record = true) {
      if (!this.templateData) return;
      if (record) this._pushUndo();
      this.tctx.putImageData(this.templateData, 0, 0);
      this._textureChanged();
      this._setDirty(record);
    }

    toBase64() {
      return this.texture.toDataURL("image/png").split(",")[1];
    }

    download(filename = "skin.png") {
      // El launcher guarda el archivo desde Rust (en su ventana no hay
      // descargas del navegador).
      if (this.options.onDownload) return this.options.onDownload(this.toBase64(), filename);
      const a = document.createElement("a");
      a.href = this.texture.toDataURL("image/png");
      a.download = filename;
      document.body.append(a);
      a.click();
      a.remove();
    }

    markSaved() {
      this._setDirty(false);
    }

    isDirty() {
      return this.dirty;
    }

    setStatus(text, isError = false) {
      this.status.textContent = text || "";
      this.status.classList.toggle("ss-error", isError);
    }

    destroy() {
      cancelAnimationFrame(this._frame);
      this._resizeObserver?.disconnect();
      window.removeEventListener("pointerup", this._onWindowUp);
      this.root.replaceChildren();
    }

    /* ---------------- Interfaz ---------------- */

    _buildDom() {
      const root = this.root;
      root.classList.add("ss-root");
      root.innerHTML = `
<div class="ss-viewer">
  <canvas class="ss-gl" aria-label="Vista 360 de la skin"></canvas>
  <div class="ss-hint">Arrastra para girar · rueda para acercar</div>
  <div class="ss-viewer-bar">
    <button type="button" class="ss-btn" data-act="spin" aria-pressed="true" title="Girar solo">${icon("rotate")}Girar</button>
    <button type="button" class="ss-btn" data-act="paint3d" aria-pressed="false" title="Pintar directamente sobre el modelo">${icon("brush")}Pintar en 3D</button>
  </div>
</div>
<div class="ss-side">
  <div class="ss-tools">
    <button type="button" class="ss-btn" data-tool="pencil" title="Lápiz">${icon("pencil")}Lápiz</button>
    <button type="button" class="ss-btn" data-tool="eraser" title="Devuelve los píxeles de la plantilla">${icon("eraser")}Borrador</button>
    <button type="button" class="ss-btn" data-tool="fill" title="Rellenar un área del mismo color">${icon("fill")}Cubeta</button>
    <button type="button" class="ss-btn" data-tool="picker" title="Tomar un color de la skin">${icon("picker")}Cuentagotas</button>
    <input type="color" class="ss-color" title="Color" value="${this.color}">
    <span class="ss-sep"></span>
    <button type="button" class="ss-btn" data-act="undo" title="Deshacer (Ctrl+Z)">${icon("undo")}</button>
    <button type="button" class="ss-btn" data-act="redo" title="Rehacer (Ctrl+Y)">${icon("redo")}</button>
  </div>
  <div class="ss-palette"></div>
  <div class="ss-sheet"><canvas class="ss-2d" width="${SIZE * ZOOM}" height="${SIZE * ZOOM}" aria-label="Textura de la skin"></canvas></div>
  <div class="ss-file">
    <button type="button" class="ss-btn" data-act="upload">${icon("upload")}Cargar PNG</button>
    <button type="button" class="ss-btn" data-act="download">${icon("download")}Descargar PNG</button>
    <button type="button" class="ss-btn" data-act="template">${icon("reset")}Empezar desde la plantilla</button>
    <input type="file" accept="image/png" hidden>
  </div>
  <div class="ss-status" role="status"></div>
</div>`;
      this.gl_canvas = root.querySelector(".ss-gl");
      this.viewer = root.querySelector(".ss-viewer");
      this.sheet = root.querySelector(".ss-2d");
      this.sctx = this.sheet.getContext("2d");
      this.colorInput = root.querySelector(".ss-color");
      this.fileInput = root.querySelector("input[type=file]");
      this.status = root.querySelector(".ss-status");
      const palette = root.querySelector(".ss-palette");
      for (const hex of PALETTE) {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "ss-swatch";
        b.style.background = hex;
        b.title = hex;
        b.addEventListener("click", () => this._setColor(hex));
        palette.append(b);
      }
      this._syncToolButtons();
    }

    _syncToolButtons() {
      for (const b of this.root.querySelectorAll("[data-tool]")) b.setAttribute("aria-pressed", String(b.dataset.tool === this.tool));
      this.root.querySelector('[data-act="spin"]').setAttribute("aria-pressed", String(this.autoRotate));
      this.root.querySelector('[data-act="paint3d"]').setAttribute("aria-pressed", String(this.paint3d));
      this.viewer.classList.toggle("ss-painting", this.paint3d);
      this.root.querySelector(".ss-hint").textContent = this.paint3d
        ? "Clic para pintar · arrastra con el botón derecho para girar"
        : "Arrastra para girar · rueda para acercar";
      const undo = this.root.querySelector('[data-act="undo"]');
      const redo = this.root.querySelector('[data-act="redo"]');
      if (undo) undo.disabled = this.undoStack.length === 0;
      if (redo) redo.disabled = this.redoStack.length === 0;
    }

    _setColor(hex) {
      this.color = hex;
      this.colorInput.value = hex;
      if (this.tool === "eraser" || this.tool === "picker") this.tool = "pencil";
      this._syncToolButtons();
    }

    _setDirty(value) {
      this.dirty = value;
      this.options.onChange?.(value);
    }

    /* ---------------- Carga de imágenes ---------------- */

    async _loadTemplate() {
      const img = await loadImage(this.templateUrl);
      const c = document.createElement("canvas");
      c.width = c.height = SIZE;
      const ctx = c.getContext("2d");
      ctx.drawImage(img, 0, 0);
      this.templateData = ctx.getImageData(0, 0, SIZE, SIZE);
    }

    async _loadSrc(src, record) {
      const img = await loadImage(src);
      if (img.naturalWidth !== SIZE || img.naturalHeight !== SIZE) {
        throw new Error(`La skin debe medir 64×64 píxeles (esta mide ${img.naturalWidth}×${img.naturalHeight}).`);
      }
      if (record) this._pushUndo();
      this.tctx.clearRect(0, 0, SIZE, SIZE);
      this.tctx.drawImage(img, 0, 0);
      this._textureChanged();
      if (record) this._setDirty(true);
    }

    /* ---------------- Edición ---------------- */

    _pushUndo() {
      this.undoStack.push(this.tctx.getImageData(0, 0, SIZE, SIZE));
      if (this.undoStack.length > MAX_UNDO) this.undoStack.shift();
      this.redoStack = [];
      this._syncToolButtons();
    }

    undo() {
      if (!this.undoStack.length) return;
      this.redoStack.push(this.tctx.getImageData(0, 0, SIZE, SIZE));
      this.tctx.putImageData(this.undoStack.pop(), 0, 0);
      this._textureChanged();
      this._setDirty(true);
      this._syncToolButtons();
    }

    redo() {
      if (!this.redoStack.length) return;
      this.undoStack.push(this.tctx.getImageData(0, 0, SIZE, SIZE));
      this.tctx.putImageData(this.redoStack.pop(), 0, 0);
      this._textureChanged();
      this._setDirty(true);
      this._syncToolButtons();
    }

    _beginStroke() {
      if (this.tool === "picker") return;
      this._pushUndo();
      this._strokeChanged = false;
    }

    _endStroke() {
      if (this._strokeChanged) this._setDirty(true);
      else if (this.tool !== "picker" && this.undoStack.length) {
        this.undoStack.pop(); // trazo sin cambios: no ocupa un deshacer
        this._syncToolButtons();
      }
      this._last = null;
    }

    _applyAt(x, y) {
      if (x < 0 || y < 0 || x >= SIZE || y >= SIZE) return;
      if (this.tool === "picker") {
        const d = this.tctx.getImageData(x, y, 1, 1).data;
        if (d[3] > 0) this._setColor(rgbaToHex(d[0], d[1], d[2]));
        return;
      }
      if (this.tool === "fill") {
        if (this._floodFill(x, y, hexToRgba(this.color))) this._strokeChanged = true;
        this._textureChanged();
        return;
      }
      const points = this._last ? this._line(this._last[0], this._last[1], x, y) : [[x, y]];
      this._last = [x, y];
      const img = this.tctx.getImageData(0, 0, SIZE, SIZE);
      const rgba = hexToRgba(this.color);
      for (const [px, py] of points) {
        const i = (py * SIZE + px) * 4;
        const src = this.tool === "eraser" ? this.templateData.data.slice(i, i + 4) : rgba;
        if (img.data[i] !== src[0] || img.data[i + 1] !== src[1] || img.data[i + 2] !== src[2] || img.data[i + 3] !== src[3]) {
          img.data.set(src, i);
          this._strokeChanged = true;
        }
      }
      this.tctx.putImageData(img, 0, 0);
      this._textureChanged();
    }

    _line(x0, y0, x1, y1) {
      const pts = [];
      const dx = Math.abs(x1 - x0), dy = -Math.abs(y1 - y0);
      const sx = x0 < x1 ? 1 : -1, sy = y0 < y1 ? 1 : -1;
      let err = dx + dy;
      for (;;) {
        pts.push([x0, y0]);
        if (x0 === x1 && y0 === y1) break;
        const e2 = 2 * err;
        if (e2 >= dy) { err += dy; x0 += sx; }
        if (e2 <= dx) { err += dx; y0 += sy; }
      }
      return pts;
    }

    _floodFill(x, y, rgba) {
      const img = this.tctx.getImageData(0, 0, SIZE, SIZE);
      const d = img.data;
      const start = (y * SIZE + x) * 4;
      const target = d.slice(start, start + 4);
      if (target.every((v, k) => v === rgba[k])) return false;
      const same = (i) => d[i] === target[0] && d[i + 1] === target[1] && d[i + 2] === target[2] && d[i + 3] === target[3];
      const stack = [[x, y]];
      while (stack.length) {
        const [px, py] = stack.pop();
        if (px < 0 || py < 0 || px >= SIZE || py >= SIZE) continue;
        const i = (py * SIZE + px) * 4;
        if (!same(i)) continue;
        d.set(rgba, i);
        stack.push([px + 1, py], [px - 1, py], [px, py + 1], [px, py - 1]);
      }
      this.tctx.putImageData(img, 0, 0);
      return true;
    }

    _textureChanged() {
      this._textureDirty = true;
      this._drawSheet();
    }

    _drawSheet() {
      const ctx = this.sctx;
      const s = ZOOM;
      ctx.clearRect(0, 0, SIZE * s, SIZE * s);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(this.texture, 0, 0, SIZE * s, SIZE * s);
      // Zonas que no usa el modelo, oscurecidas.
      ctx.fillStyle = "rgba(8, 12, 16, 0.62)";
      for (let y = 0; y < SIZE; y++)
        for (let x = 0; x < SIZE; x++) if (!this.mask[y * SIZE + x]) ctx.fillRect(x * s, y * s, s, s);
      ctx.strokeStyle = "rgba(255,255,255,0.06)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (let i = 0; i <= SIZE; i += 1) {
        ctx.moveTo(i * s + 0.5, 0);
        ctx.lineTo(i * s + 0.5, SIZE * s);
        ctx.moveTo(0, i * s + 0.5);
        ctx.lineTo(SIZE * s, i * s + 0.5);
      }
      ctx.stroke();
      if (this.hover) {
        ctx.strokeStyle = "#ffffff";
        ctx.lineWidth = 2;
        ctx.strokeRect(this.hover[0] * s + 1, this.hover[1] * s + 1, s - 2, s - 2);
      }
    }

    _setHover(pixel) {
      const same = pixel && this.hover && pixel[0] === this.hover[0] && pixel[1] === this.hover[1];
      if (same || (!pixel && !this.hover)) return;
      this.hover = pixel;
      this._drawSheet();
    }

    /* ---------------- WebGL ---------------- */

    _initGl() {
      const gl = this.gl_canvas.getContext("webgl", { antialias: true, premultipliedAlpha: false, preserveDrawingBuffer: false });
      if (!gl) {
        this.root.querySelector(".ss-hint").textContent = "Tu sistema no permite la vista 3D (WebGL).";
        return;
      }
      this.gl = gl;
      const vs = `attribute vec3 aPos;attribute vec2 aUv;attribute float aShade;uniform mat4 uMvp;varying vec2 vUv;varying float vShade;
        void main(){vUv=aUv;vShade=aShade;gl_Position=uMvp*vec4(aPos,1.0);}`;
      const fs = `precision mediump float;uniform sampler2D uTex;varying vec2 vUv;varying float vShade;
        void main(){vec4 c=texture2D(uTex,vUv);if(c.a<0.1)discard;gl_FragColor=vec4(c.rgb*vShade,1.0);}`;
      const compile = (type, src) => {
        const sh = gl.createShader(type);
        gl.shaderSource(sh, src);
        gl.compileShader(sh);
        return sh;
      };
      const prog = gl.createProgram();
      gl.attachShader(prog, compile(gl.VERTEX_SHADER, vs));
      gl.attachShader(prog, compile(gl.FRAGMENT_SHADER, fs));
      gl.linkProgram(prog);
      gl.useProgram(prog);
      this.prog = prog;
      const buffer = (data, name, size) => {
        const b = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, b);
        gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
        const loc = gl.getAttribLocation(prog, name);
        gl.enableVertexAttribArray(loc);
        gl.vertexAttribPointer(loc, size, gl.FLOAT, false, 0, 0);
      };
      buffer(this.mesh.pos, "aPos", 3);
      buffer(this.mesh.uv, "aUv", 2);
      buffer(this.mesh.shade, "aShade", 1);
      this.uMvp = gl.getUniformLocation(prog, "uMvp");
      this.tex = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, this.tex);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.enable(gl.DEPTH_TEST);
      this._resizeObserver = new ResizeObserver(() => this._resize());
      this._resizeObserver.observe(this.gl_canvas);
      this._resize();
    }

    _resize() {
      const dpr = window.devicePixelRatio || 1;
      const w = Math.max(1, Math.round(this.gl_canvas.clientWidth * dpr));
      const h = Math.max(1, Math.round(this.gl_canvas.clientHeight * dpr));
      if (this.gl_canvas.width !== w || this.gl_canvas.height !== h) {
        this.gl_canvas.width = w;
        this.gl_canvas.height = h;
      }
    }

    _matrices() {
      const aspect = this.gl_canvas.width / this.gl_canvas.height;
      const proj = perspective((30 * Math.PI) / 180, aspect, 0.1, 50);
      const view = multiply(translation(0, 0, -this.distance), multiply(rotationX(this.pitch), rotationY(this.yaw)));
      const model = translation(0, -this.mesh.centerY, 0);
      return multiply(proj, multiply(view, model));
    }

    _tick(time) {
      this._frame = requestAnimationFrame((t) => this._tick(t));
      const dt = this._lastTime ? Math.min(0.1, (time - this._lastTime) / 1000) : 0;
      this._lastTime = time;
      if (this.autoRotate && !this._dragging && !this._painting3d) this.yaw += dt * 0.6;
      const gl = this.gl;
      if (!gl) return;
      if (this._textureDirty) {
        gl.bindTexture(gl.TEXTURE_2D, this.tex);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, this.texture);
        this._textureDirty = false;
      }
      gl.viewport(0, 0, this.gl_canvas.width, this.gl_canvas.height);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.useProgram(this.prog);
      gl.uniformMatrix4fv(this.uMvp, false, new Float32Array(this._matrices()));
      gl.drawArrays(gl.TRIANGLES, 0, this.mesh.count);
    }

    /* Píxel de la textura bajo el cursor en la vista 3D (o null). */
    _pick(clientX, clientY) {
      const rect = this.gl_canvas.getBoundingClientRect();
      const nx = ((clientX - rect.left) / rect.width) * 2 - 1;
      const ny = 1 - ((clientY - rect.top) / rect.height) * 2;
      const inv = invert(this._matrices());
      const near = transformPoint(inv, nx, ny, -1, 1);
      const far = transformPoint(inv, nx, ny, 1, 1);
      const o = [near[0] / near[3], near[1] / near[3], near[2] / near[3]];
      const f = [far[0] / far[3], far[1] / far[3], far[2] / far[3]];
      const d = [f[0] - o[0], f[1] - o[1], f[2] - o[2]];
      let best = null;
      for (const t of this.mesh.tris) {
        const e1 = [t.pb[0] - t.pa[0], t.pb[1] - t.pa[1], t.pb[2] - t.pa[2]];
        const e2 = [t.pc[0] - t.pa[0], t.pc[1] - t.pa[1], t.pc[2] - t.pa[2]];
        const p = [d[1] * e2[2] - d[2] * e2[1], d[2] * e2[0] - d[0] * e2[2], d[0] * e2[1] - d[1] * e2[0]];
        const det = e1[0] * p[0] + e1[1] * p[1] + e1[2] * p[2];
        if (Math.abs(det) < 1e-9) continue;
        const invDet = 1 / det;
        const s = [o[0] - t.pa[0], o[1] - t.pa[1], o[2] - t.pa[2]];
        const u = (s[0] * p[0] + s[1] * p[1] + s[2] * p[2]) * invDet;
        if (u < 0 || u > 1) continue;
        const q = [s[1] * e1[2] - s[2] * e1[1], s[2] * e1[0] - s[0] * e1[2], s[0] * e1[1] - s[1] * e1[0]];
        const v = (d[0] * q[0] + d[1] * q[1] + d[2] * q[2]) * invDet;
        if (v < 0 || u + v > 1) continue;
        const dist = (e2[0] * q[0] + e2[1] * q[1] + e2[2] * q[2]) * invDet;
        if (dist <= 0 || (best && dist >= best.dist)) continue;
        // Un poco hacia el centro del triángulo para no caer en el píxel vecino.
        const w = 1 - u - v;
        const k = 0.002;
        const bu = u * (1 - k) + k / 3, bv = v * (1 - k) + k / 3, bw = w * (1 - k) + k / 3;
        const tu = t.ua[0] * bw + t.ub[0] * bu + t.uc[0] * bv;
        const tv = t.ua[1] * bw + t.ub[1] * bu + t.uc[1] * bv;
        best = { dist, pixel: [Math.min(SIZE - 1, Math.floor(tu * SIZE)), Math.min(SIZE - 1, Math.floor(tv * SIZE))] };
      }
      return best ? best.pixel : null;
    }

    /* ---------------- Eventos ---------------- */

    _bindEvents() {
      const root = this.root;
      root.querySelectorAll("[data-tool]").forEach((b) =>
        b.addEventListener("click", () => {
          this.tool = b.dataset.tool;
          this._syncToolButtons();
        }),
      );
      this.colorInput.addEventListener("input", () => this._setColor(this.colorInput.value));
      const act = (name, fn) => root.querySelector(`[data-act="${name}"]`).addEventListener("click", fn);
      act("undo", () => this.undo());
      act("redo", () => this.redo());
      act("spin", () => {
        this.autoRotate = !this.autoRotate;
        this._syncToolButtons();
      });
      act("paint3d", () => {
        this.paint3d = !this.paint3d;
        this._syncToolButtons();
      });
      act("download", () => this.download(this.options.downloadName || "skin.png"));
      act("template", () => {
        this.resetToTemplate(true);
        this.setStatus("Skin restablecida a la plantilla. Puedes deshacerlo.");
      });
      act("upload", () => this.fileInput.click());
      this.fileInput.addEventListener("change", async () => {
        const file = this.fileInput.files?.[0];
        this.fileInput.value = "";
        try {
          await this.loadFile(file);
          this.setStatus("Skin cargada. Guárdala para usarla en el juego.");
        } catch (e) {
          this.setStatus(e.message, true);
        }
      });

      // Lienzo 2D
      const sheetPixel = (e) => {
        const r = this.sheet.getBoundingClientRect();
        return [Math.floor(((e.clientX - r.left) / r.width) * SIZE), Math.floor(((e.clientY - r.top) / r.height) * SIZE)];
      };
      this.sheet.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        this.sheet.setPointerCapture(e.pointerId);
        this._painting2d = true;
        this._beginStroke();
        this._applyAt(...sheetPixel(e));
      });
      this.sheet.addEventListener("pointermove", (e) => {
        const p = sheetPixel(e);
        this._setHover(p);
        if (this._painting2d && this.tool !== "fill") this._applyAt(...p);
      });
      this.sheet.addEventListener("pointerleave", () => this._setHover(null));
      this.sheet.addEventListener("pointerup", () => {
        if (!this._painting2d) return;
        this._painting2d = false;
        this._endStroke();
      });

      // Vista 3D: girar o pintar
      const canvas = this.gl_canvas;
      canvas.addEventListener("contextmenu", (e) => e.preventDefault());
      canvas.addEventListener("pointerdown", (e) => {
        canvas.setPointerCapture(e.pointerId);
        const paint = this.paint3d && e.button === 0;
        if (paint) {
          const p = this._pick(e.clientX, e.clientY);
          this._painting3d = true;
          this._beginStroke();
          if (p) this._applyAt(...p);
        } else {
          this._dragging = true;
          this._dragX = e.clientX;
          this._dragY = e.clientY;
          canvas.classList.add("ss-dragging");
        }
      });
      canvas.addEventListener("pointermove", (e) => {
        if (this._dragging) {
          this.yaw += (e.clientX - this._dragX) * 0.01;
          this.pitch = Math.max(-1.2, Math.min(1.2, this.pitch + (e.clientY - this._dragY) * 0.01));
          this._dragX = e.clientX;
          this._dragY = e.clientY;
          return;
        }
        if (!this.paint3d) return;
        const p = this._pick(e.clientX, e.clientY);
        this._setHover(p);
        if (this._painting3d && p && this.tool !== "fill") this._applyAt(...p);
        else if (this._painting3d && !p) this._last = null;
      });
      this._onWindowUp = () => {
        if (this._painting3d) {
          this._painting3d = false;
          this._endStroke();
        }
        this._dragging = false;
        canvas.classList.remove("ss-dragging");
      };
      window.addEventListener("pointerup", this._onWindowUp);
      canvas.addEventListener("pointerleave", () => {
        if (this.paint3d) this._setHover(null);
      });
      canvas.addEventListener(
        "wheel",
        (e) => {
          e.preventDefault();
          this.distance = Math.max(this.fitDistance * 0.35, Math.min(this.fitDistance * 1.4, this.distance * (e.deltaY > 0 ? 1.1 : 0.9)));
        },
        { passive: false },
      );
      root.addEventListener("keydown", (e) => {
        if (!(e.ctrlKey || e.metaKey)) return;
        if (e.key.toLowerCase() === "z" && !e.shiftKey) { e.preventDefault(); this.undo(); }
        else if (e.key.toLowerCase() === "y" || (e.key.toLowerCase() === "z" && e.shiftKey)) { e.preventDefault(); this.redo(); }
      });
      root.tabIndex = -1;
    }
  }

  window.SkinStudio = SkinStudio;
})();
