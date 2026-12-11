# 棚(Tana)の引き継ぎ

最終更新: 2026-12-11. ファイルの一覧と決まりは`AGENTS.md`.

## 今の状態と次にやること

- 2026-12-11に, hikidashi v1と並行して実装を始めることにした(F80). 範囲は絞らず, 決まっている機能は全部作る(F82). クレートはF83, `hikidashi-core`は`main`(F78), hikidashiの窓まわりの部品は写す(F79). 写した後のhikidashiの直しは`tools/check-hikidashi.sh`で追う(F81).
- 一覧の細部はモックで決めている(初版の回答はF85〜F92, 2回目はF93, F94, 通しのOKはF95). 回答のたびに残った確認事項だけのモックを出し直し, 最後に通しのモックを出す(スキル`ui-mock`の8, 9).
- 実装はcodex-loopで3つの計画に分けて進める(ユーザー了承 2026-12-11). `main`に土台(Cargoのワークスペース, e2eのworkflow, `data/SKK-JISYO.L`)を置いた.

## 回答待ち

- codex-loopの1つ目の計画(`.codex-loop/plan.md`. `tana-base`. T1〜T6)の承認. 2つ目(ファイルの操作)と3つ目(右の窓とポケット, Favorites, 設定, 簡易な中身, hikidashiとの連携, 配る準備)は, 1つ目が済んでから計画を書く.
