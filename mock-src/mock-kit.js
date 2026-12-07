// モックの部品(動き. ui-mockスキルのひな形). 見本ページで, 案A/B/Cを選びながら, 場面を1つずつ進めて見比べる.
//   const k = WkMock.page({ root, W, H, groups, steps, render, notes });
// groups: [{ key, title, options: [{ value, label, note }] }]   … 案の選択. 選んだ値は render(S, choice) に渡る
// steps:  [{ caption, apply(S) }]                                … 場面. apply で状態Sを変える(最初の場面から順に当てる)
// 軸の欄: scenes(比べる場面の番号)があれば, その場面の画面を切り出して置く. code(拡張などが書くもの. HTML)とmark(画面の中の data-x の値. 空白区切り)があれば,
//   コードを見せ, 画面の中でそのコードから描かれる部分(data-x がmarkに入る要素)を青い点線で囲む
// render(S, choice, ctx): 画面を描く. ctx.layer(名前)で層の要素, ctx.flash(名前)で一度だけの動きの印
(() => {
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const store = {
    get(k) { try { return JSON.parse(localStorage.getItem(k)); } catch (e) { return null; } },
    set(k, v) { try { localStorage.setItem(k, JSON.stringify(v)); } catch (e) { /* 保存できなくても動く */ } },
  };

  // 画面: 決まった大きさ(W×H)で描き, 置き場所の幅に合わせて縮める
  // 狭い画面(携帯)では0.8倍より小さくせず, 横にスクロールして見る. 字が読めなくなるため
  const MIN_SCALE = 0.8;
  function screen(el, W, H) {
    el.classList.add("mk-screen");
    el.innerHTML = `<div class="mk-sizer"><div class="mk-stage" style="width:${W}px;height:${H}px"></div></div>`;
    const sizer = el.firstChild;
    const stage = sizer.firstChild;
    const fit = () => {
      const k = Math.max(el.clientWidth / W, MIN_SCALE);
      const pan = el.clientWidth / W < MIN_SCALE;
      el.classList.toggle("is-pan", pan);
      sizer.style.width = Math.round(W * k) + "px";
      sizer.style.height = Math.round(H * k) + "px";
      stage.style.transform = `scale(${k})`;
      stage.dataset.k = k;
    };
    new ResizeObserver(fit).observe(el);
    fit();
    return stage;
  }
  // 横にスクロールしているとき, 見てほしい部品(画面の中の要素)が真ん中に来るようにする
  function focus(stage, target) {
    const el = stage.closest(".mk-screen");
    if (!el || !el.classList.contains("is-pan") || !target) return;
    const k = +stage.dataset.k || 1;
    // 見せたい部品が画面より広いときは, 左端をそろえる(題と欄の名前が見えるように)
    const left = target.offsetLeft * k, w = target.offsetWidth * k;
    el.scrollLeft = Math.max(0, w > el.clientWidth ? left - 8 : left + w / 2 - el.clientWidth / 2);
  }

  // 案の選択
  function options(el, groups, choice, onChange, peek) {
    el.classList.add("mk-options");
    el.innerHTML = groups.map((g) =>
      `<section class="mk-opt" data-key="${g.key}"><h2>${esc(g.title)}</h2><div class="mk-seg" role="group" aria-label="${esc(g.title)}">` +
      g.options.map((o) => `<button type="button" id="opt-${g.key}-${o.value}" data-value="${o.value}">${esc(o.label)}</button>`).join("") +
      `</div><p></p>` +
      (g.code ? `<div class="mk-code"><div class="mk-code__head">${esc(g.codeTitle || "拡張のファイルに書くこと")}</div><pre>${g.code}</pre>` +
        `<div class="mk-code__foot">${g.mark ? "↓ 引き出しが描く所: 下の画面の<span class=\"mk-mark\">青い点線</span>の部分" : esc(g.codeNote || "")}</div></div>` : "") +
      (g.scenes ? `<div class="mk-peeks">${g.scenes.map((i) => `<figure class="mk-peek" data-scene="${i}"${g.mark ? ` data-mark="${g.mark}"` : ""}><div class="mk-peek__box"></div><figcaption></figcaption></figure>`).join("")}</div>` : "") +
      `</section>`).join("");
    const sync = () => groups.forEach((g) => {
      const sec = el.querySelector(`[data-key="${g.key}"]`);
      sec.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.value === choice[g.key])));
      const o = g.options.find((x) => x.value === choice[g.key]);
      sec.querySelector("p").textContent = o ? o.note : "";
      if (peek) sec.querySelectorAll(".mk-peek").forEach((f) => peek(f, g, choice));
    });
    el.addEventListener("click", (e) => {
      const b = e.target.closest("button[data-value]");
      if (!b) return;
      choice[b.closest(".mk-opt").dataset.key] = b.dataset.value;
      sync(); onChange();
    });
    sync();
    return sync;
  }

  // 軸の欄の小さな画面: 場面iを, 選んだ案で描き, 見てほしい部品(cfg.focus)の周りだけを切り出す
  function peekView(fig, W, H) {
    if (fig._stage) return fig._stage;
    const box = fig.querySelector(".mk-peek__box");
    box.innerHTML = `<div class="mk-stage" style="width:${W}px;height:${H}px"></div>`;
    fig._stage = box.firstChild;
    return fig._stage;
  }
  function cropTo(fig, stage, target, W, H) {
    const box = fig.querySelector(".mk-peek__box");
    const pad = 12;
    stage.style.transform = "none";
    let x = 0, y = 0, w = W, h = H;
    if (target) {
      const sr = stage.getBoundingClientRect(), tr = target.getBoundingClientRect(), k0 = sr.width / W || 1;
      x = Math.max(0, (tr.left - sr.left) / k0 - pad); y = Math.max(0, (tr.top - sr.top) / k0 - pad);
      w = Math.min(W - x, tr.width / k0 + pad * 2); h = Math.min(H - y, tr.height / k0 + pad * 2);
    }
    const fit = () => {
      const k = Math.min(1, (box.parentElement.clientWidth || w) / w);
      box.style.width = Math.round(w * k) + "px"; box.style.height = Math.round(h * k) + "px";
      stage.style.transform = `scale(${k}) translate(${-x}px, ${-y}px)`;
    };
    fig._fit = fit;
    if (!fig._ro) { fig._ro = new ResizeObserver(() => fig._fit && fig._fit()); fig._ro.observe(fig); }
    fit();
  }

  // ページ全体: 画面, 再生の操作, 案の選択
  function page(cfg) {
    const { root, W, H, groups, steps, render } = cfg;
    root.classList.add("mk-root");
    const saveKey = "mk-choice-" + (cfg.id || "page");
    // 最初は各軸の1つ目. cfg.defaults(決まった案など)があればそれ. このブラウザーで選んだものがあればそれ
    const choice = Object.assign({}, ...groups.map((g) => ({ [g.key]: g.options[0].value })), cfg.defaults || {}, store.get(saveKey) || {});
    const peeking = groups.some((g) => g.scenes);
    root.innerHTML = (peeking ? `<div class="mk-options-host"></div><h2 class="mk-sub">通しで見る(場面を順に)</h2>` : "") + `<div class="mk-screen-host"></div>` +
      `<div class="mk-player"><div class="mk-bar">` +
      `<button type="button" class="mk-btn is-primary" id="mk-play">再生</button>` +
      `<button type="button" class="mk-btn" id="mk-prev" aria-label="前の場面">←</button>` +
      `<button type="button" class="mk-btn" id="mk-next" aria-label="次の場面">→</button>` +
      `<div class="mk-dots"></div></div><p class="mk-caption" aria-live="polite"></p></div>` +
      (peeking ? "" : `<div class="mk-options-host"></div>`) +
      `<section class="mk-answer"><h2>回答</h2><label for="mk-note">ひとこと(任意. 直してほしいところなど)</label>` +
      `<textarea id="mk-note" rows="2"></textarea><pre class="mk-answer__text"></pre>` +
      `<div class="mk-bar"><button type="button" class="mk-btn is-primary" id="mk-copy">回答をコピー</button><span class="mk-copied" aria-live="polite"></span></div></section>`;
    const stage = screen(root.querySelector(".mk-screen-host"), W, H);
    const layers = {};
    const ctx = {
      stage,
      layer(name) {
        if (!layers[name]) { const d = document.createElement("div"); d.className = "mk-layer mk-layer--" + name; stage.append(d); layers[name] = d; }
        return layers[name];
      },
      flash: {}, // この場面で一度だけ動かすもの(前の場面からの変化)
      choice,
    };
    const dots = root.querySelector(".mk-dots"), caption = root.querySelector(".mk-caption"), play = root.querySelector("#mk-play");
    dots.innerHTML = steps.map((s, i) => `<button type="button" class="mk-dot" data-i="${i}" aria-label="場面${i + 1}">${i + 1}</button>`).join("");
    let cur = 0, timer = null;

    function stateAt(i) {
      const S = cfg.initial ? cfg.initial() : {};
      for (let k = 0; k <= i; k++) steps[k].apply(S, choice);
      return S;
    }
    function show(i, animate) {
      cur = Math.max(0, Math.min(steps.length - 1, i));
      const prev = cur > 0 ? stateAt(cur - 1) : null, S = stateAt(cur);
      ctx.flash = animate && prev ? (cfg.diff ? cfg.diff(prev, S) : {}) : {};
      render(S, choice, ctx);
      focus(stage, cfg.focus ? cfg.focus(S, choice, stage) : stage.querySelector("[data-focus]"));
      const axes = groups.filter((g) => g.scenes && g.scenes.includes(cur)).map((g) => g.title.split(".")[0]);
      caption.innerHTML = steps[cur].caption + (axes.length ? ` <span class="mk-axes">この場面で比べる軸: ${axes.join(", ")}</span>` : "");
      dots.querySelectorAll(".mk-dot").forEach((d, k) => { d.classList.toggle("is-cur", k === cur); d.classList.toggle("is-done", k < cur); });
      if (cfg.after) cfg.after(S, choice, ctx);
    }
    function stop() { clearTimeout(timer); timer = null; play.textContent = "再生"; }
    function tick() {
      if (cur >= steps.length - 1) { stop(); return; }
      show(cur + 1, true);
      timer = setTimeout(tick, reduce ? 4000 : (steps[cur].ms || 2600));
    }
    play.addEventListener("click", () => {
      if (timer) { stop(); return; }
      play.textContent = "止める";
      if (cur >= steps.length - 1) show(0, false);
      timer = setTimeout(tick, steps[cur].ms || 2000);
    });
    root.querySelector("#mk-prev").addEventListener("click", () => { stop(); show(cur - 1, false); });
    root.querySelector("#mk-next").addEventListener("click", () => { stop(); show(cur + 1, true); });
    dots.addEventListener("click", (e) => { const d = e.target.closest(".mk-dot"); if (d) { stop(); show(+d.dataset.i, true); } });
    // 回答: 選んだ案とひとことを, 会話に貼れる文にする(選んだ内容はこのブラウザーにしか残らず, 作った人には届かないため)
    const note = root.querySelector("#mk-note"), answer = root.querySelector(".mk-answer__text"), copied = root.querySelector(".mk-copied");
    note.value = store.get(saveKey + "-note") || "";
    const answerText = () => [`${cfg.title || document.title}の回答`]
      .concat(groups.map((g) => { const o = g.options.find((x) => x.value === choice[g.key]); return `${g.title}: ${o ? o.label : ""}`; }))
      .concat(note.value.trim() ? ["ひとこと: " + note.value.trim()] : []).join("\n");
    const syncAnswer = () => { answer.textContent = answerText(); copied.textContent = ""; };
    note.addEventListener("input", () => { store.set(saveKey + "-note", note.value); syncAnswer(); });
    root.querySelector("#mk-copy").addEventListener("click", () => {
      const text = answerText();
      const fallback = () => {
        const r = document.createRange(); r.selectNodeContents(answer);
        const sel = getSelection(); sel.removeAllRanges(); sel.addRange(r);
        copied.textContent = "選択しました. Ctrl+C(スマホは長押し)でコピーしてください.";
      };
      try {
        navigator.clipboard.writeText(text).then(() => { copied.textContent = "コピーしました. 会話に貼り付けてください."; }, fallback);
      } catch (e) { fallback(); }
    });
    const peek = peeking ? (fig, g, ch) => {
      const i = +fig.dataset.scene;
      const stage = peekView(fig, W, H);
      const pctx = { stage, flash: {}, choice: ch, layer(name) {
        let d = stage.querySelector(".mk-layer--" + name);
        if (!d) { d = document.createElement("div"); d.className = "mk-layer mk-layer--" + name; stage.append(d); }
        return d;
      } };
      const S = stateAt(i);
      render(S, ch, pctx);
      const kc = stage.querySelector(".mk-keycap"); if (kc) kc.hidden = true;
      (g.mark || "").split(/\s+/).filter(Boolean).forEach((t) => stage.querySelectorAll(`[data-x="${t}"]`).forEach((e) => e.classList.add("mk-x")));
      cropTo(fig, stage, cfg.focus ? cfg.focus(S, ch, stage) : null, W, H);
      const cap = steps[i].caption.replace(/<[^>]+>/g, "");
      fig.querySelector("figcaption").innerHTML = `<button type="button" class="mk-jump" data-i="${i}">場面${i + 1}</button> ${esc(cap)}`;
    } : null;
    options(root.querySelector(".mk-options-host"), groups, choice, () => { store.set(saveKey, choice); syncAnswer(); show(cur, false); }, peek);
    root.addEventListener("click", (e) => {
      const j = e.target.closest(".mk-jump"); if (!j) return;
      stop(); show(+j.dataset.i, false);
      root.querySelector(".mk-screen-host").scrollIntoView({ behavior: reduce ? "auto" : "smooth", block: "start" });
    });
    syncAnswer();
    show(0, false);
    return { show, choice, ctx };
  }

  // 部品のHTML. アプリ固有の部品(窓, ダイアログ, 通知など)はプロジェクトのkitでここに足す
  const parts = {
    keycap(label) { return `<div class="mk-keycap"${label ? "" : " hidden"}>${esc(label || "")}</div>`; },
  };

  // できたもの(画像, ファイル, 出力)の一覧
  function strip(el, title, empty) {
    el.classList.add("mk-strip");
    el.innerHTML = `<h2>${esc(title)}</h2><div class="mk-strip__list"></div>`;
    const list = el.querySelector(".mk-strip__list");
    return (shots, newest) => {
      list.innerHTML = shots.length
        ? shots.map((s, i) => `<figure class="mk-shot${i === shots.length - 1 && newest ? " is-new" : ""}" style="margin:0">${s.svg}<figcaption>${esc(s.name)}</figcaption></figure>`).join("")
        : `<p class="mk-strip__empty">${esc(empty)}</p>`;
      list.scrollLeft = list.scrollWidth;
    };
  }

  window.Mock = { page, screen, options, strip, parts, esc, reduce };
})();
