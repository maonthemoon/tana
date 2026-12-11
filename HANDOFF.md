# 棚(Tana)の引き継ぎ

最終更新: 2026-12-11. ファイルの一覧と決まりは`AGENTS.md`.

## 今の状態と次にやること

- 2026-12-11に, hikidashi v1と並行して実装を始めることにした(F80). 範囲は絞らず, 決まっている機能は全部作る(F82). クレートはF83, `hikidashi-core`は`main`(F78), hikidashiの窓まわりの部品は写す(F79). 写した後のhikidashiの直しは`tools/check-hikidashi.sh`で追う(F81).
- 一覧の細部はモックで決めている(初版の回答はF85〜F92, 2回目はF93, F94, 通しのOKはF95). 回答のたびに残った確認事項だけのモックを出し直し, 最後に通しのモックを出す(スキル`ui-mock`の8, 9).
- 実装はcodex-loopで3つの計画に分けて進める(ユーザー了承 2026-12-11). 1つ目の計画`tana-base`(土台と一覧. T1〜T6)は2026-12-11に済み, `main`に入れた(737a91a). 指摘ごとの判断は`.codex-loop/decisions.md`, 消費は`.codex-loop/usage.md`(どちらもgitの管理外).
- 2つ目の計画`tana-fileops`(ファイルの操作. T1〜T6. クリップボード, 同じ名前の画面, 進み具合, 名前の変更, 新しいフォルダー, ごみ箱, 元に戻す, ドラッグ, 右クリック. 細部の決定はF96〜F98)は2026-12-11に済み, `main`に入れた(54f6181). e2eは全ケースが通った(ケース11は1つ目の計画のテストが`main`でも落ちたので, ファイルを外で作って名前の付け替えで一度に入れる形に直した). 指摘ごとの判断は`.codex-loop/decisions.md`.
- 次: 3つ目の計画`tana-panes`(`.codex-loop/plan.md`. T1〜T6)の承認待ち. モックの回答はF100〜F105に書き, 通しのモック(`mock-src/rest.html`. https://claude.ai/artifact/BPV8c6rFJvh4yseaJ1npcN)を出した. 承認を受けたら, `zip`と`roxmltree`と`windows`の機能(`Data_Pdf`など)を`main`の`Cargo.toml`に足して`cargo fetch`し, codex-loopを始める. 設定の画面を作るときは, hikidashiの`dark.rs`のコンボボックスのダーク(06beed9)も写す(計画のT5に入れた).
- hikidashiの`paint.rs`の直し(9bd934d, 81e58be. 日本語入力の変換中の文字を入力欄の中に描く`ime_inline.rs`. K123)は未`ack`. 棚のパスの欄, 絞り込みの欄, 名前の変更も標準のEDITなので, 3つ目の計画に写す作業として入れるかを計画を見せるときに聞く.
- 3つ目の計画の材料: `.codex-loop/scout/plan3-mock-spec.md`(モックから抜き出した仕様)と`plan3-code.md`(右の窓などを足すときに直すコードの場所, hikidashiから写すもの). どちらもgitの管理外.
- 会社PCで確かめていないこと(全部作った後に見る. F82): 本物のBoxとネットワークドライブ, 一覧を出す速さ, 日本語入力, Boxが出す変更の知らせの量(F93).

## 回答待ち

- なし.
