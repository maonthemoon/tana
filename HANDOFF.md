# 棚(Tana)の引き継ぎ

このフォルダーは, hikidashiの兄弟アプリの設計を置く場所. hikidashiのv0.2系と`wip/v1`の作業には影響させない(`決定事項.md`のF8). hikidashiの`HANDOFF.md`と決定事項には書かない.

- `設計.md`: 何を作るか, 窓と操作, 確かめていないこと.
- `決定事項.md`: 決めたこと(F1〜).
- `渡しの構想メモ.md`: ユーザーが別に壁打ちした元の構想(渡し). 一部は`設計.md`で置き換わった(例: 2面の窓は「必要なときだけ」にした).
- `mock-src/index.html`: 窓の形のモック. artifactは https://claude.ai/artifact/2kVhbukWWGj7Tpe7JG3teZ (slug `0e2bcecb-8d85-408c-9f75-b7f29d0b038e`).
- `mock-src/collect.html`: 集める, 送るのモック(F14, F15). artifactは https://claude.ai/artifact/5Q57KTRhhcVmfQ15vJY8Mk (slug `239d318d-db2a-4b13-a2cf-d91d24922fb7`).
- `mock-src/pocket.html`: ポケットのモック(F20, F21). artifactは https://claude.ai/artifact/DarpukgFY5Jkz8Pd2i8JeZ (slug `65e7ea2a-6a21-4d81-bf42-3aff2aeb192e`).
- `mock-src/keys.html`: キーのモック(回答待ち). 「元の面」を「取り込み欄」と呼び直した. artifactは https://claude.ai/artifact/RJh4nbxCheV7bkQv1NdV8r (slug `c4d3a9bc-b977-448a-b6b5-94dc4b141567`).

## 今の状態と次にやること

- 設計の壁打ちの途中. 窓の形, 絞り込み, 取り込み, ポケット, 窓の開き方まで決めた.
- 名前は棚(Tana)に決めた(F11).
- 次: キーの割り当てを決める.
- 実装はhikidashi v1の決まっていることを作り終えてから(F9). その前に, 会社PCで一覧を読む速さを測る小さなexeを作る.

## 回答待ち

- `mock-src/keys.html`の回答: 1. 取り込みで移動するキー(A `Shift+Enter` / B `Ctrl+X`してから`Enter`), 2. ポケットに入れるキー(A `Ctrl+P` / B `Ctrl+Shift+C` / C `Insert`), ほかのキーの案でよいか.
