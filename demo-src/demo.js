// 動くデモ. <div class="demo" data-scenes="all"></div>に5つの場面(タブ付き)を,
// data-scenes="offline"のように場面の名前(romaji, offline, preview, pane, pocket)を書くと, その場面だけを繰り返す.
// 窓の形と画面の文言は棚に合わせる(crates/app/src/win/paint.rs, panes.rs, preview/draw.rs, read_folder.rs, crates/core/src/messages.rs).
// ファイル名, フォルダー名, 会社名は架空のもの.
(() => {
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

  // ---------- アイコン(架空の形. 本物のアプリのアイコンは使わない) ----------
  const BAND = { xl: "#788c5d", pp: "#d97757", pdf: "#c46686", doc: "#6a9bcc", img: "#5b9bb0", txt: "#9a9890" };
  const FOLDER = `<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M1.5 4.5A1.5 1.5 0 0 1 3 3h4.2l1.8 2h8a1.5 1.5 0 0 1 1.5 1.5v9.5a1.5 1.5 0 0 1-1.5 1.5H3a1.5 1.5 0 0 1-1.5-1.5z" fill="#d9b06c"/><path d="M1.5 7.5h17V16a1.5 1.5 0 0 1-1.5 1.5H3A1.5 1.5 0 0 1 1.5 16z" fill="#e3c59a"/></svg>`;
  const icon = (t) => `<span class="ti">${t === "fd" ? FOLDER : `<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5 1.5h7.5l4 4v13H5z" fill="#fff" stroke="#c9c6bb"/><path d="M12.5 1.5v4h4" fill="none" stroke="#c9c6bb"/><rect x="2" y="9.5" width="10" height="6.5" rx="1.5" fill="${BAND[t]}"/></svg>`}</span>`;
  // 窓の左上(棚はアイコンを持たないので, Windowsの既定の形に寄せる)
  const APPICON = `<span class="tw__appicon"><svg viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="2.5" width="13" height="11" rx="1.5" fill="#fff" stroke="#8d8b84"/><rect x="1.5" y="2.5" width="13" height="3" fill="#a8b8cc" stroke="#8d8b84"/></svg></span>`;

  // ---------- フォルダーの中身(名前順. フォルダーが先) ----------
  const F = (n, t, d, s = "") => ({ n, t, d, s });
  const ME = "C:\\Users\\me";
  const DOCS = ME + "\\Documents";
  const BOX = ME + "\\Box\\案件";
  const SHARE = "\\\\fileserver\\share";
  const EIGYO = [
    F("写真", "fd", "12/02 09:00"), F("旧資料", "fd", "2025/11/20"),
    F("2026見積一覧.xlsx", "xl", "12/11 10:05", "86 KB"), F("会社案内_2026.pdf", "pdf", "10/14 13:20", "3.2 MB"),
    F("名刺_発注.pdf", "pdf", "12/03 15:41", "210 KB"), F("打合せメモ.txt", "txt", "12/12 11:30", "2 KB"),
    F("提案資料_v3.pptx", "pp", "12/10 18:05", "12.8 MB"), F("未提出_一覧.xlsx", "xl", "12/09 09:12", "31 KB"),
    F("納品書_1128.pdf", "pdf", "11/28 15:00", "120 KB"), F("見本_カタログ.pdf", "pdf", "11/05 10:00", "8.4 MB"),
    F("見積依頼.pdf", "pdf", "12/08 16:22", "640 KB"), F("見積書_A社.xlsx", "xl", "12/11 17:12", "48 KB"),
    F("見積書_B社.xlsx", "xl", "12/12 09:48", "52 KB"), F("請求書_1130.pdf", "pdf", "11/30 09:40", "95 KB"),
    F("議事録_1204.docx", "doc", "12/04 12:00", "61 KB"),
  ];
  // ローマ字の照合の結果(棚はhikidashiと同じ辞書で読みに広げる. デモは打った途中ごとの結果を書いておく)
  const ROMAJI = {
    m: ["2026見積一覧.xlsx", "名刺_発注.pdf", "打合せメモ.txt", "未提出_一覧.xlsx", "見本_カタログ.pdf", "見積依頼.pdf", "見積書_A社.xlsx", "見積書_B社.xlsx"],
    mi: ["2026見積一覧.xlsx", "未提出_一覧.xlsx", "見本_カタログ.pdf", "見積依頼.pdf", "見積書_A社.xlsx", "見積書_B社.xlsx"],
    mit: ["2026見積一覧.xlsx", "未提出_一覧.xlsx", "見積依頼.pdf", "見積書_A社.xlsx", "見積書_B社.xlsx"],
    mits: ["2026見積一覧.xlsx", "見積依頼.pdf", "見積書_A社.xlsx", "見積書_B社.xlsx"],
    mitsu: ["2026見積一覧.xlsx", "見積依頼.pdf", "見積書_A社.xlsx", "見積書_B社.xlsx"],
    a: ["案件A"], an: ["案件A"], ank: ["案件A"],
    t: ["提出用", "予定表_12月.xlsx"], te: ["提出用", "予定表_12月.xlsx"], tei: ["提出用", "予定表_12月.xlsx"], teis: ["提出用"],
  };
  const DOCS_ROWS = [F("営業", "fd", "12/12 11:30"), F("提出用", "fd", "12/12 09:00"), F("案件A", "fd", "12/12 17:30"), F("経費", "fd", "11/30 18:20"), F("予定表_12月.xlsx", "xl", "12/01 08:50", "24 KB")];
  const ANKEN = [
    F("図面", "fd", "12/08 14:20"), F("打合せ", "fd", "12/01 09:30"),
    F("仕様_比較表.xlsx", "xl", "12/10 16:42", "48 KB"), F("仕様書_rev2.pdf", "pdf", "12/11 09:15", "2.4 MB"),
    F("提案書_A社.pptx", "pp", "12/09 18:05", "9.6 MB"), F("現場写真_01.jpg", "img", "12/05 11:02", "3.1 MB"),
    F("議事録_1209.docx", "doc", "12/09 12:00", "58 KB"),
  ];
  const DL = [
    F("agenda_1215.docx", "doc", "12/12 16:02", "34 KB"), F("仕様書_rev3.pdf", "pdf", "12/12 17:20", "2.6 MB"),
    F("回路図_v2.pdf", "pdf", "12/12 17:21", "880 KB"), F("打合せメモ_1211.txt", "txt", "12/11 11:30", "2 KB"),
    F("納品書_1128.pdf", "pdf", "11/28 15:00", "120 KB"), F("製品写真_01.png", "img", "12/09 10:12", "1.8 MB"),
    F("請求書_1130.pdf", "pdf", "11/30 09:40", "95 KB"),
  ];
  const byName = (list, names) => names.map((n) => list.find((f) => f.n === n));
  const FAVS = [["Downloads", ME + "\\Downloads"], ["Documents", DOCS], ["案件A", DOCS + "\\案件A"], ["提出用", DOCS + "\\提出用"], ["案件", BOX], ["share", SHARE]];
  const HINT = " · Ctrl+→ / ← copy · Shift move · Ctrl+P to Pocket · Ctrl+Tab tabs · Esc close"; // panes.rsのHINT
  const nameOf = (path) => path.split("\\").filter(Boolean).pop();

  // Excelのシートの中身(架空)
  const SHEETS = [
    { name: "比較", rows: [["項目", "A社", "B社", "C社"], ["単価", "12,500", "11,800", "13,200"], ["納期(日)", "14", "21", "10"], ["保守", "1年", "2年", "1年"], ["送料", "込み", "別", "込み"], ["評価", "○", "△", "○"]] },
    { name: "価格", rows: [["品名", "数量", "単価", "金額"], ["筐体 試作", "2", "48,000", "96,000"], ["基板 改版", "5", "12,500", "62,500"], ["評価費", "1", "80,000", "80,000"], ["治具", "3", "6,000", "18,000"], ["", "", "合計", "256,500"]] },
    { name: "条件", rows: [["条件", "内容"], ["支払い", "月末締め翌月末"], ["有効期限", "発行から30日"], ["納品場所", "本社 3階"]] },
  ];

  // ---------- 1つのフォルダーの欄 ----------
  const pane = (path, rows, o = {}) => ({ kind: "folder", path, rows, all: rows.length, sel: [], top: 0, glow: {}, filter: null, edit: null, drop: false, loading: false, error: null, ...o });

  // ---------- 場面(台本) ----------
  const ALL = [
    {
      id: "romaji",
      tab: "ローマ字で絞り込み",
      caption: "<strong>日本語入力を切り替えずに, 日本語のファイルに絞る.</strong> フォルダーの一覧で<code>mitsu</code>と打つと, 絞り込みの欄が出て, 打つたびに一覧が減り, 「見積」の付くファイルだけが残ります. 辞書は同梱で, 設定は要りません.",
      async run(h) {
        const L = pane(DOCS + "\\営業", EIGYO);
        h.set({ fav: true, left: L });
        await h.wait(1000);
        let q = "";
        for (const ch of "mitsu") {
          await h.type(ch);
          q += ch;
          L.filter = q;
          L.rows = byName(EIGYO, ROMAJI[q]);
          L.sel = [L.rows[0].n];
          h.render();
          await h.wait(380);
        }
        await h.wait(2600);
      },
    },
    {
      id: "offline",
      tab: "固まらない",
      caption: "<strong>つながらない場所で, 待たされない.</strong> オフラインのBoxのフォルダーは, 一覧を読みにいかず, すぐ<code>Box is offline</code>と出します. 共有フォルダーは, 先にサーバーにつながるかを2秒まで確かめ, つながらなければ<code>Can't reach fileserver</code>と出します. 確かめている間もマウスとキーは効き, ほかのフォルダーへ移れます.",
      async run(h) {
        const L = pane(ME + "\\Downloads", DL);
        h.set({ fav: true, left: L });
        await h.wait(900);
        // Boxのフォルダー(オフライン)
        await h.press("Ctrl+L");
        L.edit = { text: L.path, all: true }; L.drop = true; h.render();
        await h.wait(600);
        await h.press("Ctrl+V");
        L.edit = { text: BOX }; L.drop = false; h.render();
        await h.wait(700);
        await h.press("Enter");
        Object.assign(L, { edit: null, path: BOX, rows: [], all: 0, sel: [], error: "Box is offline" });
        h.render(); h.glowStatus();
        await h.wait(2400);
        // つながらない共有フォルダー
        await h.press("Ctrl+L");
        L.edit = { text: L.path, all: true }; L.drop = true; h.render();
        await h.wait(500);
        await h.press("Ctrl+V");
        L.edit = { text: SHARE }; L.drop = false; h.render();
        await h.wait(700);
        await h.press("Enter");
        Object.assign(L, { edit: null, path: SHARE, error: null });
        h.render();
        await h.wait(400); // 0.4秒たっても読めなければ Loading…
        L.loading = true; h.render();
        // 確かめている間もカーソルは動き, Favoritesの行が反応する
        h.pointerAt(".tw__rows", 0.55, 0.45);
        await h.wait(150);
        await h.moveTo(".tw__fav > :nth-child(3)", 400, 1); // Documents
        await h.wait(250);
        await h.moveTo(".tw__fav > :nth-child(2)", 300, 0); // Downloads
        await h.wait(500);
        Object.assign(L, { loading: false, error: "Can't reach fileserver" }); // 2秒で打ち切る
        h.render(); h.glowStatus();
        await h.wait(1300);
        // 別のフォルダーへ移る(選ぶとFavoritesの欄は閉じる)
        await h.click();
        h.S.fav = false; h.S.hot = null;
        Object.assign(L, { path: ME + "\\Downloads", rows: DL, all: DL.length, error: null });
        h.render();
        await h.wait(500);
        h.pointerOff();
        await h.wait(1600);
      },
    },
    {
      id: "preview",
      tab: "Spaceで中身",
      caption: "<strong>Spaceで, 開かずに中身を見る.</strong> Excelは表と, 下にシート名の並びが出ます. <kbd>→</kbd>で次のシート, <kbd>↓</kbd>で次のファイル. PDFは下にページ番号が出て, <kbd>→</kbd>でページを送ります. もう一度<kbd>Space</kbd>で閉じます.",
      async run(h) {
        const L = pane(DOCS + "\\案件A", ANKEN, { sel: ["打合せ"] });
        h.set({ fav: true, left: L });
        await h.wait(900);
        await h.press("↓");
        L.sel = ["仕様_比較表.xlsx"]; h.render();
        await h.wait(700);
        await h.press("Space");
        h.S.pv = { n: "仕様_比較表.xlsx", t: "xl", loading: true, sheet: 0 }; h.render();
        await h.wait(300);
        h.S.pv.loading = false; h.render();
        await h.wait(1700);
        await h.press("→");
        h.S.pv.sheet = 1; h.render();
        await h.wait(1700);
        await h.press("↓");
        L.sel = ["仕様書_rev2.pdf"];
        h.S.pv = { n: "仕様書_rev2.pdf", t: "pdf", loading: true, page: 1 }; h.render();
        await h.wait(300);
        h.S.pv.loading = false; h.render();
        await h.wait(2000);
        await h.press("Space");
        h.S.pv = null; h.render();
        await h.wait(1300);
      },
    },
    {
      id: "pane",
      tab: "右の窓",
      caption: "<strong>右にもう1つのフォルダーを出して, 送る.</strong> <kbd>Tab</kbd>で右の窓が出て, Favoritesから行き先を選びます. 左で選んだファイルを<kbd>Ctrl</kbd>+<kbd>→</kbd>で右へコピー. 間の帯の→と←のボタンでも送れ, <kbd>Shift</kbd>を足すと移動です.",
      async run(h) {
        const L = pane(ME + "\\Downloads", DL);
        h.set({ left: L });
        await h.wait(900);
        await h.press("Tab");
        h.S.right = { kind: "choose", sel: 0 }; h.S.active = "right"; h.render();
        await h.wait(900);
        await h.press("↓"); h.S.right.sel = 1; h.render();
        await h.wait(250);
        await h.press("↓"); h.S.right.sel = 2; h.render();
        await h.wait(500);
        await h.press("Enter");
        h.S.right = pane(DOCS + "\\案件A", ANKEN); h.render();
        await h.wait(1000);
        await h.press("Tab");
        h.S.active = "left"; h.render();
        await h.wait(400);
        await h.press("↓"); L.sel = ["agenda_1215.docx"]; h.render();
        await h.wait(200);
        await h.press("↓"); L.sel = ["仕様書_rev3.pdf"]; h.render();
        await h.wait(200);
        await h.press("Shift+↓"); L.sel = ["仕様書_rev3.pdf", "回路図_v2.pdf"]; h.render();
        await h.wait(800);
        await h.press("Ctrl+→");
        h.S.lane = "send"; h.render();
        await h.wait(250);
        h.S.lane = null;
        const R = h.S.right;
        R.rows = [...ANKEN.slice(0, 4), DL[1], DL[2], ...ANKEN.slice(4)];
        R.all = R.rows.length;
        h.S.msg = "Copied 2 items to 案件A";
        h.render(); h.glowRows(R, ["仕様書_rev3.pdf", "回路図_v2.pdf"]); h.glowStatus();
        await h.wait(3000);
      },
    },
    {
      id: "pocket",
      tab: "ポケット",
      caption: "<strong>あちこちのファイルをポケットに集めて, 1か所へまとめて貼る.</strong> 「営業」で1つ, 「案件A」で2つ選んで<kbd>Ctrl</kbd>+<kbd>P</kbd>. 右の窓の<code>Pocket</code>のタブに3件たまります. 貼る先の「提出用」で<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>を押すと, 3件をまとめてコピーします. 入れるときはファイルを動かさず, 場所を覚えるだけです.",
      async run(h) {
        const L = pane(DOCS + "\\営業", EIGYO, { sel: ["見積書_A社.xlsx"], top: 4 }); // 選んだ行が見える所まで下げておく
        h.set({ left: L });
        const S = h.S;
        await h.wait(1000);
        await h.press("Ctrl+P");
        S.pocket = [{ ...EIGYO[11], from: "営業" }];
        S.msg = "Added 見積書_A社.xlsx to Pocket (1)"; h.render(); h.glowStatus();
        await h.wait(1700);
        // 上の階層へ戻り, ローマ字で「案件A」に絞って入る
        await h.press("Backspace");
        S.msg = null;
        Object.assign(L, { path: DOCS, rows: DOCS_ROWS, all: DOCS_ROWS.length, sel: ["営業"], top: 0 }); h.render();
        await h.wait(600);
        await h.typeFilter(L, DOCS_ROWS, "ank");
        await h.wait(500);
        await h.press("Enter");
        Object.assign(L, { path: DOCS + "\\案件A", rows: ANKEN, all: ANKEN.length, filter: null, sel: [] }); h.render();
        await h.wait(600);
        for (const n of ["図面", "打合せ", "仕様_比較表.xlsx"]) {
          await h.press("↓"); L.sel = [n]; h.render();
          await h.wait(120);
        }
        await h.press("Shift+↓"); L.sel = ["仕様_比較表.xlsx", "仕様書_rev2.pdf"]; h.render();
        await h.wait(600);
        await h.press("Ctrl+P");
        S.pocket.push({ ...ANKEN[2], from: "案件A" }, { ...ANKEN[3], from: "案件A" });
        S.msg = "Added 2 items to Pocket (3)"; h.render(); h.glowStatus();
        await h.wait(1700);
        // 右の窓のPocketのタブ
        await h.press("Tab");
        S.msg = null; S.right = { kind: "choose", sel: 0 }; S.active = "right"; h.render();
        await h.wait(700);
        await h.press("Ctrl+Tab");
        S.right = { kind: "pocket", sel: [] }; h.render();
        await h.wait(2000);
        // 送り先へ移って貼る
        await h.press("Tab");
        S.active = "left"; h.render();
        await h.wait(400);
        await h.press("Backspace");
        Object.assign(L, { path: DOCS, rows: DOCS_ROWS, all: DOCS_ROWS.length, sel: ["案件A"] }); h.render();
        await h.wait(500);
        await h.typeFilter(L, DOCS_ROWS, "teis");
        await h.wait(500);
        await h.press("Enter");
        Object.assign(L, { path: DOCS + "\\提出用", rows: [], all: 0, filter: null, sel: [] }); h.render();
        await h.wait(1000);
        await h.press("Ctrl+Shift+V");
        L.rows = [ANKEN[2], ANKEN[3], EIGYO[11]]; L.all = 3;
        S.msg = "Copied 3 items to 提出用";
        h.render(); h.glowRows(L, L.rows.map((f) => f.n)); h.glowStatus();
        await h.wait(3000);
      },
    },
  ];

  // ---------- 1つのデモ ----------
  function start(root, SCENES) {
    root.innerHTML = `<div class="demo-tabs" role="tablist" aria-label="デモの場面"></div><div class="desk" aria-live="off"><div class="tw" hidden></div><div class="pointer" hidden><svg viewBox="0 0 18 26" aria-hidden="true"><path d="M1.5 1.5v19.5l5-4.6 3.4 7.6 3.3-1.5-3.3-7.5h6.8z" fill="#fff" stroke="#141413" stroke-width="1.4" stroke-linejoin="round"/></svg></div><div class="keycap" hidden></div><span class="desk__note">ブラウザーで再現したデモです</span></div><p class="demo-caption"></p>`;
    const desk = root.querySelector(".desk");
    const win = desk.querySelector(".tw");
    const ptr = desk.querySelector(".pointer");
    const keycap = desk.querySelector(".keycap");
    const tabs = root.querySelector(".demo-tabs");
    const caption = root.querySelector(".demo-caption");

    let S = {};
    const fresh = () => ({ fav: false, hot: null, left: null, right: null, active: "left", lane: null, msg: null, sglow: 0, pv: null, pocket: [], ptr: null });

    // ---------- 描く ----------
    const rowHtml = (f, P) => `<div class="tr${P.sel.includes(f.n) ? " is-sel" : ""}${P.glow[f.n] ? " is-glow" + P.glow[f.n] : ""}">${icon(f.t)}<span class="tn">${esc(f.n)}</span><span class="td">${esc(f.d)}</span><span class="ts">${esc(f.s)}</span></div>`;
    const cols = `<div class="tw__cols"><span class="tn">Name ▲</span><span class="td">Modified</span><span class="ts">Size</span></div>`;
    const favRows = (cls, sel, hot, paths) => FAVS.map(([n, p], i) => `<div class="${cls}${i === sel ? " is-sel" : ""}${i === hot ? " is-hot" : ""}">${icon("fd")}<span>${esc(n)}</span>${paths ? `<small>${esc(p)}</small>` : ""}</div>`).join("");

    function pathHtml(P) {
      if (P.edit) {
        const t = esc(P.edit.text);
        return `<div class="tw__path is-edit">${P.edit.all ? `<span><mark>${t}</mark></span>` : `<span>${t}</span><span class="caret" aria-hidden="true"></span>`}</div>`;
      }
      return `<div class="tw__path"><span>${esc(P.path)}</span></div>`;
    }

    function folderPane(P, side) {
      const star = side === "left" ? `<span class="tw__star${S.fav ? " is-on" : ""}">☆</span>` : "";
      const drop = P.drop ? `<div class="tw__drop"><div class="tw__drophead"><span>Favorites</span><span>Alt+↑/↓ to reorder</span></div>${favRows("dr", -1, -1, true)}</div>` : "";
      const filter = P.filter ? `<div class="tw__filter"><span class="q">${esc(P.filter)}<span class="caret" aria-hidden="true"></span></span><small>${P.rows.length} of ${P.all} · Esc clears</small></div>` : "";
      return `<div class="tw__pathline">${star}${pathHtml(P)}</div>${drop}${filter}${cols}<div class="tw__rows">${P.rows.slice(P.top).map((f) => rowHtml(f, P)).join("")}</div>`;
    }

    function rightPane(R) {
      const count = S.pocket.length ? `<span class="cnt">${S.pocket.length}</span>` : "";
      const pocket = R.kind === "pocket";
      const folderTab = R.kind === "folder" ? nameOf(R.path) : "Choose a folder";
      const head = `<div class="tw__tabs"><span class="tw__tab${pocket ? "" : " is-on"}">${esc(folderTab)}</span><span class="tw__tab${pocket ? " is-on" : ""}">Pocket${count}</span><span class="sp"></span>${pocket ? `<span class="tw__clear">Clear</span>` : ""}<span class="tw__x">×</span></div>`;
      if (R.kind === "choose") {
        return head + `<div class="tw__pathline"><div class="tw__path is-ph"><span>Type a path or pick a favorite</span></div></div><div class="tw__choosehead"><span>Favorites</span></div><div class="tw__rows">${favRows("dr", R.sel, -1, true)}</div>`;
      }
      if (pocket) {
        const rows = S.pocket.map((f) => `<div class="tr is-pocket">${icon(f.t)}<span class="tn">${esc(f.n)}<small>from ${esc(f.from)}</small></span></div>`).join("");
        return head + `<div class="tw__pathline"><div class="tw__path"><span>Pocket</span></div></div><div class="tw__cols"><span class="tn">Name</span></div><div class="tw__rows">${rows}</div>`;
      }
      return head + folderPane(R, "right");
    }

    function sheetHtml(sh) {
      const letters = "ABCDE".slice(0, sh.rows[0].length);
      return `<table class="sheet"><tr><th></th>${[...letters].map((c) => `<th>${c}</th>`).join("")}</tr>` +
        sh.rows.map((r, i) => `<tr><th>${i + 1}</th>${r.map((v) => `<td class="${/^[\d,]+$/.test(v) ? "num" : ""}">${esc(v)}</td>`).join("")}</tr>`).join("") + `</table>`;
    }
    function previewHtml(pv) {
      const head = `<div class="pv__head">${icon(pv.t)}<span class="pv__name">${esc(pv.n)}</span><span class="pv__x">✕</span></div>`;
      let body;
      if (pv.loading) body = `<div class="pv__body"><span class="pv__loading">Loading…</span></div>`;
      else if (pv.t === "xl") body = `<div class="pv__body is-xl">${sheetHtml(SHEETS[pv.sheet])}<div class="pv__sheets">${SHEETS.map((s, i) => `<span class="${i === pv.sheet ? "is-on" : ""}">${esc(s.name)}</span>`).join("")}</div></div>`;
      else body = `<div class="pv__body"><div class="pv__pdf"><b>仕様書 rev2</b><i></i><i style="width:82%"></i><div class="fig"></div><i></i><i style="width:64%"></i><i style="width:90%"></i><i style="width:76%"></i></div><span class="pv__page">Page ${pv.page} of 12</span></div>`;
      const nav = pv.loading ? "" : pv.t === "xl" ? " · ← → sheet" : " · ← → page";
      return head + body + `<div class="pv__foot">↑ ↓ previous / next${nav} · Enter opens · Space or Esc closes</div>`;
    }

    // 下の帯(folder_view.rsのstatus, panes.rsのstatus_line)
    function statusText() {
      const two = !!S.right;
      const P = two && S.active === "right" ? S.right : S.left;
      let t;
      if (S.msg) t = S.msg;
      else if (P.kind === "pocket") t = `${S.pocket.length} items`;
      else if (P.kind === "choose") t = "0 items";
      else if (P.error) t = P.error;
      else if (P.loading) t = "Loading…";
      else t = `${P.rows.length} items` + (P.sel.length ? ` · ${P.sel.length} selected` : "");
      return t + (two ? HINT : "");
    }

    function render() {
      const two = !!S.right;
      let body = "";
      if (S.fav) body += `<div class="tw__fav"><div class="tw__favhead">Favorites</div>${favRows("fr", -1, S.hot, false)}</div>`;
      body += `<div class="tw__pane${S.active === "left" ? " is-active" : ""}">${folderPane(S.left, "left")}</div>`;
      if (two) {
        const off = S.right.kind === "choose";
        body += `<div class="tw__lane"><span class="abtn${off ? " is-off" : ""}${S.lane === "send" ? " is-press" : ""}">→</span><span class="abtn${off ? " is-off" : ""}">←</span></div>`;
        body += `<div class="tw__pane${S.active === "right" ? " is-active" : ""}">${rightPane(S.right)}</div>`;
      }
      win.className = "tw" + (two ? " is-two" : "");
      win.innerHTML = `<div class="tw__title">${APPICON}<span class="tw__name">${esc(nameOf(S.left.path))}</span><span class="tw__ctl"><span>&#x2500;</span><span>&#x25A2;</span><span>&#x2715;</span></span></div>` +
        `<div class="tw__body">${body}</div><div class="tw__status${S.sglow ? " is-glow" + S.sglow : ""}">${esc(statusText())}</div>` +
        (S.pv ? `<div class="tw__pv">${previewHtml(S.pv)}</div>` : "");
      win.hidden = false;
      if (S.ptr) {
        ptr.hidden = false;
        ptr.className = "pointer" + (S.ptr.down ? " is-down" : "");
        ptr.style.transform = `translate(${Math.round(S.ptr.x)}px, ${Math.round(S.ptr.y)}px)`;
      } else ptr.hidden = true;
    }

    // ---------- 再生 ----------
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
    let run = 0, current = 0, seen = false, keyToken = 0;
    class Stop extends Error {}
    const wait = (ms, id) => new Promise((ok, ng) => setTimeout(() => (id === run ? ok() : ng(new Stop())), reduce ? 0 : ms));
    // 台本と並んで進む変化(行や帯を光らせて薄める). 場面が替わったら何もしない
    const later = (ms, id, fn) => setTimeout(() => { if (id === run) { fn(); render(); } }, reduce ? 0 : ms);

    // 要素の中の位置(割合)を, 机の中の座標にする
    function spot(sel, fx = 0.3, fy = 0.5) {
      const el = win.querySelector(sel);
      const d = desk.getBoundingClientRect();
      if (!el) return { x: d.width / 2, y: d.height / 2 };
      const r = el.getBoundingClientRect();
      return { x: r.left - d.left + r.width * fx, y: r.top - d.top + r.height * fy };
    }

    function helpers(id) {
      const h = {
        get S() { return S; },
        set(o) { S = Object.assign(fresh(), o); render(); },
        render,
        wait: (ms) => wait(ms, id),
        async press(label) {
          const t = ++keyToken;
          keycap.textContent = label;
          keycap.hidden = false;
          await wait(260, id);
          keycap.classList.add("is-down");
          await wait(140, id);
          keycap.classList.remove("is-down");
          later(700, id, () => { if (t === keyToken) keycap.hidden = true; });
        },
        async type(ch) {
          const t = ++keyToken;
          keycap.textContent = ch;
          keycap.hidden = false;
          keycap.classList.add("is-down");
          await wait(110, id);
          keycap.classList.remove("is-down");
          later(500, id, () => { if (t === keyToken) keycap.hidden = true; });
        },
        // 一覧で打って絞る. 合ったうちの先頭を選ぶ
        async typeFilter(P, list, text) {
          let q = "";
          for (const ch of text) {
            await h.type(ch);
            q += ch;
            P.filter = q;
            P.rows = byName(list, ROMAJI[q]);
            P.sel = [P.rows[0].n];
            render();
            await wait(260, id);
          }
        },
        glowRows(P, names) {
          for (const n of names) P.glow[n] = 2;
          later(1100, id, () => { for (const n of names) P.glow[n] = 1; });
          later(1600, id, () => { for (const n of names) delete P.glow[n]; });
        },
        glowStatus() {
          S.sglow = 2; render();
          later(1100, id, () => { S.sglow = 1; });
          later(1600, id, () => { S.sglow = 0; });
        },
        pointerAt(sel, fx, fy) { S.ptr = { ...spot(sel, fx, fy), down: false }; render(); },
        // カーソルを動かす. hotはカーソルが乗ったFavoritesの行
        async moveTo(sel, ms, hot = null) {
          const from = { ...S.ptr }, to = spot(sel, 0.4, 0.55), n = Math.max(1, Math.round(ms / 50));
          for (let i = 1; i <= n; i++) {
            const k = i / n, e = k < 0.5 ? 2 * k * k : 1 - (-2 * k + 2) ** 2 / 2;
            S.ptr = { x: from.x + (to.x - from.x) * e, y: from.y + (to.y - from.y) * e, down: false };
            render();
            await wait(50, id);
          }
          S.hot = hot; render();
        },
        async click() {
          S.ptr.down = true; render();
          await wait(150, id);
          S.ptr.down = false; render();
        },
        pointerOff() { S.ptr = null; render(); },
      };
      return h;
    }

    async function play(k, id) {
      const sc = SCENES[k];
      root.dataset.scene = sc.id;
      caption.innerHTML = sc.caption;
      [...tabs.children].forEach((t, i) => t.setAttribute("aria-selected", String(i === k)));
      keycap.hidden = true;
      await sc.run(helpers(id));
      await wait(600, id);
    }

    async function loop(first) {
      const id = ++run;
      try {
        for (let k = first; ; k = (k + 1) % SCENES.length) {
          current = k;
          await play(k, id);
          if (reduce) return;
        }
      } catch (e) {
        if (!(e instanceof Stop)) throw e;
      }
    }

    SCENES.forEach((sc, i) => {
      const b = document.createElement("button");
      b.type = "button"; b.className = "demo-tab"; b.setAttribute("role", "tab"); b.textContent = sc.tab;
      b.addEventListener("click", () => loop(i));
      tabs.append(b);
    });
    if (SCENES.length < 2) tabs.hidden = true;
    // 見えている間だけ動かす(1ページにいくつも置くため)
    const io = new IntersectionObserver((es) => {
      const on = es[es.length - 1].isIntersecting;
      if (on && !seen) { seen = true; loop(current); }
      else if (!on && seen) { seen = false; run++; }
    });
    io.observe(desk);
  }

  document.querySelectorAll(".demo").forEach((root) => {
    const want = (root.dataset.scenes || "all").split(" ");
    start(root, ALL.filter((sc) => want[0] === "all" || want.includes(sc.id)));
  });
})();
