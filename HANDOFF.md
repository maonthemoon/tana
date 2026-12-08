# 棚(Tana)の引き継ぎ

最終更新: 2026-12-08. ファイルの一覧と決まりは`AGENTS.md`.

## 今の状態と次にやること

- 2026-12-08に, hikidashi-devの`dev/tana/`からこのリポジトリへ履歴ごと移した(F45).
- 設計の壁打ちはF45まで. 次は, 会社PCで一覧を読む速さを測る小さなexe(実装の前の確認. `設計.md`の「確かめていないこと」).
- 実装は, hikidashi v1の決まっていることを作り終えてから(F9). 始めるときに, Cargoのワークスペースを作り, `hikidashi-core`をF45の形で読み込む.

## 回答待ち

- コピーのエンジン: Windowsの部品(`IFileOperation`)か, rustyfilesの`fastcopy.rs`を写すか.
- rustyfilesから写すときに新しく要るクレート(`notify`, `zip`, `roxmltree`など)を足してよいか.
- 配るexeを置くリポジトリ: このリポジトリを公開にするか, hikidashiのように公開と非公開に分けるか. 実装を始めるときに決める.
