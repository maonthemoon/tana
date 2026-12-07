# 棚(Tana)の引き継ぎ

このフォルダーは, hikidashiの兄弟アプリの設計を置く場所. hikidashiのv0.2系と`wip/v1`の作業には影響させない(`決定事項.md`のF8). hikidashiの`HANDOFF.md`と決定事項には書かない.

- `設計.md`: 何を作るか, 窓と操作, 確かめていないこと.
- `決定事項.md`: 決めたこと(F1〜).
- `渡しの構想メモ.md`: ユーザーが別に壁打ちした元の構想(渡し). 一部は`設計.md`で置き換わった(例: 2面の窓は「必要なときだけ」にした).
- `mock-src/index.html`: 窓の形のモック. artifactは https://claude.ai/artifact/2kVhbukWWGj7Tpe7JG3teZ (slug `0e2bcecb-8d85-408c-9f75-b7f29d0b038e`).
- `mock-src/collect.html`: 集める, 送るのモック(回答待ち). artifactは https://claude.ai/artifact/5Q57KTRhhcVmfQ15vJY8Mk (slug `239d318d-db2a-4b13-a2cf-d91d24922fb7`).

## 今の状態と次にやること

- 設計の壁打ちの途中. 窓の形と絞り込みまで決めた.
- 名前は棚(Tana)に決めた(F11).
- 次: 渡しの操作(集める, 転送先を固定して送る)の窓とキーを決める.
- 実装はhikidashi v1の決まっていることを作り終えてから(F9). その前に, 会社PCで一覧を読む速さを測る小さなexeを作る.

## 回答待ち

- `mock-src/collect.html`の回答: 1. 複数の場所から集める(A 取り込みを繰り返す / B ポケットに集めてから貼る), 2. 別の場所へ送る(A 作らない / B 送り先を打って送る).
- そのあと: キーの割り当て, 同じ名前のファイルがあるときの扱い.
