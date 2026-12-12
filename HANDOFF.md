# 棚(Tana)の引き継ぎ

最終更新: 2026-12-11. ファイルの一覧と決まりは`AGENTS.md`.

## 今の状態と次にやること

- 2026-12-11に, hikidashi v1と並行して実装を始めることにした(F80). 範囲は絞らず, 決まっている機能は全部作る(F82). クレートはF83, `hikidashi-core`は`main`(F78), hikidashiの窓まわりの部品は写す(F79). 写した後のhikidashiの直しは`tools/check-hikidashi.sh`で追う(F81).
- 一覧の細部はモックで決めている(初版の回答はF85〜F92, 2回目はF93, F94, 通しのOKはF95). 回答のたびに残った確認事項だけのモックを出し直し, 最後に通しのモックを出す(スキル`ui-mock`の8, 9).
- 実装はcodex-loopで3つの計画に分けて進める(ユーザー了承 2026-12-11). 1つ目の計画`tana-base`(土台と一覧. T1〜T6)は2026-12-11に済み, `main`に入れた(737a91a). 指摘ごとの判断は`.codex-loop/decisions.md`, 消費は`.codex-loop/usage.md`(どちらもgitの管理外).
- 2つ目の計画`tana-fileops`(ファイルの操作. T1〜T6. クリップボード, 同じ名前の画面, 進み具合, 名前の変更, 新しいフォルダー, ごみ箱, 元に戻す, ドラッグ, 右クリック. 細部の決定はF96〜F98)は2026-12-11に済み, `main`に入れた(54f6181). e2eは全ケースが通った(ケース11は1つ目の計画のテストが`main`でも落ちたので, ファイルを外で作って名前の付け替えで一度に入れる形に直した). 指摘ごとの判断は`.codex-loop/decisions.md`.
- 3つ目の計画`tana-panes`(T1〜T7. 右の窓, ポケット, Favorites, 設定の画面, 簡易な中身, hikidashiからの`--pocket`, 日本語入力の`ime_inline.rs`)は2026-12-12に済み, `main`に入れた(e0cf1b9). 全部をまとめたe2eは全ケース合格. e2eのケース11は, Actionsのマシンでは300件を置くのに385msかかって知らせが分かれるため, 「全部一覧に出る」を確かめる形に変え, 読み直しの判断は単体テストにした. 指摘ごとの判断は`.codex-loop/decisions.md`.
- 次: (1)READMEとマニュアルを書く(まだない. 全部の機能と, hikidashiのスクリプトで`Tana.exe --pocket`を呼ぶ例. スキル`readable-writing`). (2)`tools/build-exe.sh`で`bin/Tana.exe`を作ってcommitする. (3)実機の確認のページを作り, 会社PCに渡す(AGENTS.mdの「実機での確認」).
- 実機で見ること(上の確認のページに入れる): 名前の変更の欄の見た目(T5でCommon Controls v6のmanifestを入れた. パスの欄はe2eの画像で変わっていない), 設定の画面のBoxの区分で説明`Empty = found automatically`が途中で切れること, 下の「会社PCで確かめていないこと」.
- hikidashiの直しで棚に入れていないもの(`tools/check-hikidashi.sh`): `ime_inline.rs`の後の直し3件(77d7178, ba00a49, 2b94e5b. 変換中のカーソルの位置, 確かめ用のログ, 日本語入力の小窓がまだ出た件. K123)は, 棚にも入れるかを中身を見て決める. `hikidashi-core`の`main`のbd120fb(ChatGPTの書きかけを消す. K125)は棚に関係しないが, 取り込みは`cargo update -p hikidashi-core`の時にまとめて行う.
- 会社PCで確かめていないこと(全部作った後に見る. F82): 本物のBoxとネットワークドライブ, 一覧を出す速さ, 日本語入力, Boxが出す変更の知らせの量(F93).

## 回答待ち

- なし.
