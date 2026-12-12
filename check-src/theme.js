/* テーマ切替 + コードコピー + 目次の現在位置ハイライト + ドキュメントのナビ(依存なし) */
(() => {
  const root = document.documentElement;
  try { const t = new URLSearchParams(location.search).get("theme") || localStorage.getItem("theme"); if (t === "light" || t === "dark") root.dataset.theme = t; } catch (_) {}

  // ?heading=sans で見出しをゴシックに（比較用）
  try { const h = new URLSearchParams(location.search).get("heading"); if (h === "sans" || h === "serif") root.dataset.heading = h; } catch (_) {}

  const current = () => root.dataset.theme || (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
  const label = (btn) => { btn.setAttribute("aria-label", current() === "dark" ? "ライトモードに切替" : "ダークモードに切替"); btn.textContent = current() === "dark" ? "☀" : "☾"; };

  // 独自にスクロールする箱(左ナビ・右目次)の中で, 要素が見える位置までだけスクロールする(ページ自体は動かさない)
  const keepVisible = (box, el) => {
    if (!box || !el || box.scrollHeight <= box.clientHeight) return;
    const b = box.getBoundingClientRect(), r = el.getBoundingClientRect(), m = 48;
    if (r.top < b.top + m) box.scrollTop -= b.top + m - r.top;
    else if (r.bottom > b.bottom - m) box.scrollTop += r.bottom - (b.bottom - m);
  };

  document.addEventListener("DOMContentLoaded", () => {
    // ドキュメント: 左ナビのドロワー(1023px以下)
    const navBtns = document.querySelectorAll("[data-nav-toggle]");
    const setNav = (open) => {
      if (open) root.dataset.navOpen = ""; else delete root.dataset.navOpen;
      navBtns.forEach((b) => { b.setAttribute("aria-expanded", String(open)); b.setAttribute("aria-label", open ? "ナビゲーションを閉じる" : "ナビゲーションを開く"); });
    };
    navBtns.forEach((b) => b.addEventListener("click", () => setNav(!("navOpen" in root.dataset))));
    document.querySelectorAll(".docs-backdrop, .docs-sidebar a").forEach((el) => el.addEventListener("click", () => setNav(false)));
    addEventListener("keydown", (e) => { if (e.key === "Escape" && "navOpen" in root.dataset) setNav(false); });
    matchMedia("(min-width: 1024px)").addEventListener("change", (e) => { if (e.matches) setNav(false); });

    // ドキュメント: 左ナビの現在ページを見える位置に
    const sidebar = document.querySelector(".docs-sidebar");
    keepVisible(sidebar, sidebar && sidebar.querySelector('[aria-current="page"]'));

    // ドキュメント: ヘッダーの検索欄で左ナビを絞り込む(⌘K / Ctrl+Kで移動, Escで解除)
    const filter = document.querySelector("[data-nav-filter]");
    if (filter && sidebar) {
      const items = [...sidebar.querySelectorAll(".nav-list > li")];
      const apply = () => {
        const q = filter.value.trim().toLowerCase();
        items.forEach((li) => { li.hidden = !!q && !li.textContent.toLowerCase().includes(q); });
        sidebar.querySelectorAll(".nav-sub").forEach((d) => { if (q && !d.closest("li").hidden) d.open = true; });
        sidebar.querySelectorAll(".nav-group").forEach((g) => { g.hidden = !!q && !g.querySelector(".nav-list > li:not([hidden])"); });
      };
      filter.addEventListener("input", apply);
      filter.addEventListener("keydown", (e) => {
        if (e.key === "Escape") { filter.value = ""; apply(); filter.blur(); }
        if (e.key === "Enter") { const a = sidebar.querySelector(".nav-list > li:not([hidden]) a"); if (a) a.click(); }
      });
      addEventListener("keydown", (e) => { if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") { e.preventDefault(); filter.focus(); } });
    }

    // ドキュメント: 見出し(h2/h3)にアンカーリンクを付ける
    document.querySelectorAll(".docs-main :is(h2, h3)[id]").forEach((h) => {
      if (h.querySelector(".heading-anchor")) return;
      const a = document.createElement("a");
      a.className = "heading-anchor"; a.href = "#" + h.id; a.textContent = "#";
      a.setAttribute("aria-label", "この見出しへのリンク");
      h.append(a);
    });

    document.querySelectorAll("[data-theme-toggle]").forEach((btn) => {
      label(btn);
      btn.addEventListener("click", () => {
        root.dataset.theme = current() === "dark" ? "light" : "dark";
        try { localStorage.setItem("theme", root.dataset.theme); } catch (_) {}
        document.querySelectorAll("[data-theme-toggle]").forEach(label);
      });
    });

    document.querySelectorAll(".codeblock").forEach((block) => {
      const btn = block.querySelector(".copy-btn");
      const code = block.querySelector("pre");
      if (!btn || !code) return;
      btn.addEventListener("click", async () => {
        try { await navigator.clipboard.writeText(code.innerText); btn.textContent = "コピーしました"; }
        catch (_) { btn.textContent = "コピーできません"; }
        setTimeout(() => (btn.textContent = "コピー"), 1600);
      });
    });

    const links = [...document.querySelectorAll(".toc a[href^='#']")];
    // 目次: 画面上部を通過した最後の見出しを現在位置にする（初期表示は先頭, 最下部では末尾）
    const pairs = links.map((a) => [a, document.getElementById(decodeURIComponent(a.hash.slice(1)))]).filter(([, el]) => el);
    if (pairs.length) {
      const tocBox = document.querySelector(".docs-toc");
      const setActive = (link) => {
        links.forEach((a) => {
          const on = a === link;
          a.classList.toggle("is-active", on);
          if (on) a.setAttribute("aria-current", "true"); else a.removeAttribute("aria-current");
        });
        keepVisible(tocBox, link);
      };
      let ticking = false, lockUntil = 0;
      const update = () => {
        ticking = false;
        if (Date.now() < lockUntil) return; // 目次クリック直後はクリックした項目を優先
        const hdr = document.querySelector(".site-header"); // 2段ヘッダー(112px)もあるので実際の高さを使う
        const line = (hdr ? hdr.getBoundingClientRect().height : 64) + 96;
        let current = pairs[0][0];
        for (const [a, el] of pairs) { if (el.getBoundingClientRect().top <= line) current = a; else break; }
        if (innerHeight + scrollY >= document.documentElement.scrollHeight - 2) current = pairs[pairs.length - 1][0];
        setActive(current);
      };
      const onScroll = () => { if (!ticking) { ticking = true; requestAnimationFrame(update); } };
      addEventListener("scroll", onScroll, { passive: true });
      addEventListener("resize", onScroll);
      links.forEach((a) => a.addEventListener("click", () => { lockUntil = Date.now() + 1000; setActive(a); }));
      update();
    }
  });
})();
