# 棚(Tana)の引き継ぎ

最終更新: 2026-12-09. ファイルの一覧と決まりは`AGENTS.md`.

## 今の状態と次にやること

- 2026-12-08に, hikidashi-devの`dev/tana/`からこのリポジトリへ履歴ごと移した(F45).
- 設計の壁打ちはF76まで. 2026-12-09に洗い出した決まっていないこと(画面と操作)は, モック4つ(`copy.html`, `list.html`, `favs.html`, `window.html`)で全部決めた. 測るexeは作らない(F51).
- 次は, 実装に入れる時期(F9. hikidashi v1の後)まで待つ. それまでに新しく気づいた決まっていないことがあれば, ここに足して決める.
- 実装は, hikidashi v1の決まっていることを作り終えてから(F9). 始めるときに, Cargoのワークスペースを作り, `hikidashi-core`をF45の形で読み込む.

## 回答待ち

- rustyfilesから写すときに新しく要るクレート(`notify`, `zip`, `roxmltree`など)を足してよいか(測るexeの`windows`と`hikidashi-core`はF49で了承).
