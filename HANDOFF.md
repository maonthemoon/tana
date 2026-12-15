# 棚(Tana)の引き継ぎ

最終更新: 2026-12-13. ファイルの一覧と決まりは`AGENTS.md`.

## 今の状態と次にやること

- 実装は3つの計画で全部済んだ. 済んだ経緯は`HISTORY.md`.
- 2026-12-13: READMEとマニュアルを書き, `bin/Tana.exe`と`bin/SKK-JISYO.L`を作ってcommitした. 実機の確認のページ(初めての版. https://claude.ai/artifact/3AwPkxtUqcL6qtsV1sD5M2 )を出した. 中身は起動, 見た目(名前の変更の欄, 設定のBoxの説明が切れるか), 日本語入力, 速さ, Box, ネットワークドライブ, 右クリックのWindowsの項目, 暗号化されたファイル, ドラッグ, hikidashi v0.2の`[[open_with]]`.
- 2026-12-14: 紹介のページ(`docs/index.html`. 動くデモ5場面), HTMLのマニュアル(`docs/manual.html`), トレイの`Manual`を作った(F109, F110). 強みは`POSITIONING.md`. GitHub Pages(`main`の`docs/`)で出した.
- 2026-12-16: ポケットの移動を戻しても`(moved)`が残る不具合を直し(F111), `bin/Tana.exe`を作り直した. 会社PCは`git pull`で最新を受け取ってから確かめる.
- 次: ユーザーが会社PCでcloneして確認のページで確かめ, 結果をチャットに貼るのを待つ. NGと気になるを直し, OKになった項目を外して確認のページを出し直す.

## 回答待ち

- LICENSEのファイル: `Cargo.toml`は`license = "MIT"`だが, リポジトリにLICENSEのファイルがない. hikidashiと同じMITのLICENSEを足すか.
- 紹介のページの「固まらない」の文: 会社PCの確認(B1, B2, N1〜N3)の結果で直す.
- ポケットのタブでの`Ctrl+Z`: 左の欄の記録を戻す作りで, マニュアルの「フォーカスのある欄で行った操作だけを戻す」(F108)と食い違う. 直すかをユーザーに聞いている.
