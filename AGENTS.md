# 棚(Tana)

Windows向けの軽いファイルマネージャー. hikidashi(`maonthemoon/hikidashi`)の兄弟アプリ. 今は設計の段階で, コードはまだない(実装はhikidashi v1の後. `決定事項.md`のF9).

## 文書

- セッションを始めたら, まず`HANDOFF.md`を読む. `HANDOFF.md`には, 今の状態, 次にやること, 回答待ちだけを書く.
- 決めたことは`決定事項.md`の表に1行足す(`F`の番号. hikidashiの`K`, `X`とは別). 前の決定を置き換えたら, 古い行に置き換えた番号を書く. 窓や操作が変わったら`設計.md`も直す.
- ユーザーは言葉だけの質問では判断できないことがある. 画面や操作に関わることは, モックか画像を見せてから聞く.
- 画面や操作を決めるときは, スキル`ui-mock`でモックを作り, 案を選んでもらってから決める. 元は`mock-src/`に置き, artifactは非公開で出す. 選んだ案とモックのリンクは決定事項に書き, 下の表に足す.

| ファイル | 中身 |
|---|---|
| `設計.md` | 何を作るか, 窓と操作, 確かめていないこと |
| `決定事項.md` | 決めたこと(F1〜) |
| `rustyfiles調査.md` | Rust製のファイルマネージャーrustyfiles(MIT)のうち, 棚で写せる, 真似できる部分 |
| `会話の記録.md` | 設計の壁打ち(hikidashiのセッションで行った分)から棚の部分だけを抜き出したもの. 決定の元になったユーザーの使い方と考え |
| `渡しの構想メモ.md` | ユーザーが別に壁打ちした元の構想(渡し). 一部は`設計.md`で置き換わった |
| `mock-src/index.html` | 窓の形. https://claude.ai/artifact/2kVhbukWWGj7Tpe7JG3teZ (slug `0e2bcecb-8d85-408c-9f75-b7f29d0b038e`) |
| `mock-src/collect.html` | 集める, 送る(F14, F15). https://claude.ai/artifact/5Q57KTRhhcVmfQ15vJY8Mk (slug `239d318d-db2a-4b13-a2cf-d91d24922fb7`) |
| `mock-src/pocket.html` | ポケット(F20, F21). https://claude.ai/artifact/DarpukgFY5Jkz8Pd2i8JeZ (slug `65e7ea2a-6a21-4d81-bf42-3aff2aeb192e`) |
| `mock-src/keys.html` | キー(F24〜F27). https://claude.ai/artifact/RJh4nbxCheV7bkQv1NdV8r (slug `c4d3a9bc-b977-448a-b6b5-94dc4b141567`) |
| `mock-src/twopane.html` | 左右の欄と矢印. https://claude.ai/artifact/SNq3te3F9N4K7w8jU2YVa5 (slug `cd80b28a-df12-49e7-aa59-c35de5e4a936`) |
| `mock-src/modes.html` | モードとFavorites(F37, F38). https://claude.ai/artifact/NX2YjiWBnWa9FGUWNbJWMJ (slug `ae412dae-7c72-4d6f-9a40-156a02dc2455`) |

## hikidashiとの関係

- hikidashiの`hikidashi-core`をライブラリとして読み込む. 読み込み方は`決定事項.md`のF45. Raspberry Piでは, hikidashiを`~/project/work/hikidashi`にcloneしておく.
- hikidashiのコードや文書を直すときは, 先にhikidashiの`AGENTS.md`を読んで従う. hikidashiのv0.2系と`wip/v1`の作業に影響させない(ユーザーの指示).
- hikidashiから棚を呼ぶ形(ポケットへ入れる命令. F18)を変えるときは, hikidashiの文書も直す.

## 守ること

- 会社の情報(社名, 社内のホスト名, 人の名前など)を入れない.
- クレートを足すときは, 足す前にユーザーに確認する.
- rustyfiles(MIT)のコードを写すときは, 著作権表示と許諾文を`THIRD-PARTY-NOTICES.txt`に入れる. 外から取ってきたコードは読むだけにし, 実行しない.
