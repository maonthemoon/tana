# 棚(Tana)の引き継ぎ

このフォルダーは, hikidashiの兄弟アプリの設計を置く場所. hikidashiのv0.2系と`wip/v1`の作業には影響させない(`決定事項.md`のF8). hikidashiの`HANDOFF.md`と決定事項には書かない.

- `設計.md`: 何を作るか, 窓と操作, 確かめていないこと.
- `決定事項.md`: 決めたこと(F1〜).
- `rustyfiles調査.md`: Rust製のファイルマネージャーrustyfiles(MIT)のうち, 棚で写せる, 真似できる部分.
- `渡しの構想メモ.md`: ユーザーが別に壁打ちした元の構想(渡し). 一部は`設計.md`で置き換わった(例: 2面の窓は「必要なときだけ」にした).
- `mock-src/index.html`: 窓の形のモック. artifactは https://claude.ai/artifact/2kVhbukWWGj7Tpe7JG3teZ (slug `0e2bcecb-8d85-408c-9f75-b7f29d0b038e`).
- `mock-src/collect.html`: 集める, 送るのモック(F14, F15). artifactは https://claude.ai/artifact/5Q57KTRhhcVmfQ15vJY8Mk (slug `239d318d-db2a-4b13-a2cf-d91d24922fb7`).
- `mock-src/pocket.html`: ポケットのモック(F20, F21). artifactは https://claude.ai/artifact/DarpukgFY5Jkz8Pd2i8JeZ (slug `65e7ea2a-6a21-4d81-bf42-3aff2aeb192e`).
- `mock-src/keys.html`: キーのモック(F24〜F27). 「元の面」を「取り込み欄」と呼び直した. artifactは https://claude.ai/artifact/RJh4nbxCheV7bkQv1NdV8r (slug `c4d3a9bc-b977-448a-b6b5-94dc4b141567`).
- `mock-src/twopane.html`: 左右の欄と矢印のモック(軸1はF33でB. 軸2はmodes.htmlの回答で決める). artifactは https://claude.ai/artifact/SNq3te3F9N4K7w8jU2YVa5 (slug `cd80b28a-df12-49e7-aa59-c35de5e4a936`).
- `mock-src/modes.html`: モードとクイックアクセスのモック(F37, F38). artifactは https://claude.ai/artifact/NX2YjiWBnWa9FGUWNbJWMJ (slug `ae412dae-7c72-4d6f-9a40-156a02dc2455`).

## 今の状態と次にやること

- 名前は棚(Tana)に決めた(F11).
- 設計の壁打ちの続き(F28〜F44. 渡しモードとポケットモード, クイックアクセス, オフライン). 右クリックは必要な項目だけ(F44). rustyfilesを調べた(`rustyfiles調査.md`). そのあと, 会社PCで一覧を読む速さを測る小さなexe(実装の前の確認).
- 実装はhikidashi v1の決まっていることを作り終えてから(F9).

## 回答待ち

- コピーのエンジン: Windowsの部品(`IFileOperation`)か, rustyfilesの`fastcopy.rs`を写すか.
- rustyfilesから写すときに新しく要るクレート(`notify`, `zip`, `roxmltree`など)を足してよいか.
