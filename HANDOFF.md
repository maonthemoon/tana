# 棚(Tana)の引き継ぎ

このフォルダーは, hikidashiの兄弟アプリの設計を置く場所. hikidashiのv0.2系と`wip/v1`の作業には影響させない(`決定事項.md`のF8). hikidashiの`HANDOFF.md`と決定事項には書かない.

- `設計.md`: 何を作るか, 窓と操作, 確かめていないこと.
- `決定事項.md`: 決めたこと(F1〜).
- `渡しの構想メモ.md`: ユーザーが別に壁打ちした元の構想(渡し). 一部は`設計.md`で置き換わった(例: 2面の窓は「必要なときだけ」にした).
- `mock-src/index.html`: 窓の形のモック. artifactは https://claude.ai/artifact/2kVhbukWWGj7Tpe7JG3teZ (slug `0e2bcecb-8d85-408c-9f75-b7f29d0b038e`).
- `mock-src/collect.html`: 集める, 送るのモック(F14, F15). artifactは https://claude.ai/artifact/5Q57KTRhhcVmfQ15vJY8Mk (slug `239d318d-db2a-4b13-a2cf-d91d24922fb7`).
- `mock-src/pocket.html`: ポケットのモック(F20, F21). artifactは https://claude.ai/artifact/DarpukgFY5Jkz8Pd2i8JeZ (slug `65e7ea2a-6a21-4d81-bf42-3aff2aeb192e`).

## 今の状態と次にやること

- 設計の壁打ちの途中. 窓の形, 絞り込み, 取り込み, ポケットまで決めた.
- 名前は棚(Tana)に決めた(F11).
- 次: ポケットの残りの動きと, キーの割り当てを決める.
- 実装はhikidashi v1の決まっていることを作り終えてから(F9). その前に, 会社PCで一覧を読む速さを測る小さなexeを作る.

## 回答待ち

- F17とF20の合わせ方: 窓がないときにhikidashiから入れた分を, いつ空にするか. 案は「最後の窓を閉じたときだけ空にする. 窓を一度も開いていなければ, サインアウトまで残す」. 窓がなくてもポケットを持つため, 棚は窓のないまま動き続ける形になる.
- hikidashiでフォルダーを開いたとき, 棚の今の窓で開くか, 新しい窓で開くか.
- キーの割り当て(ポケットに入れる, ポケットから貼る, 取り込みで移動する).
