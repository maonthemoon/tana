# 棚(Tana)

Windows向けの軽いファイルマネージャー. hikidashi(`maonthemoon/hikidashi`)の兄弟アプリ. 2026-12-11から, hikidashi v1と並行して実装を始めた(`決定事項.md`のF80). 初めの版で範囲は絞らず, 決まっている機能は全部作る(F82).

## 文書

- セッションを始めたら, まず`HANDOFF.md`を読む. `HANDOFF.md`には, 今の状態, 次にやること, 回答待ちだけを書く.
- 決めたことは`決定事項.md`の表に1行足す(`F`の番号. hikidashiの`K`, `X`とは別). 前の決定を置き換えたら, 古い行に置き換えた番号を書く. 窓や操作が変わったら`設計.md`も直す.
- ユーザーは言葉だけの質問では判断できないことがある. 画面や操作に関わることは, モックか画像を見せてから聞く.
- 画面や操作を決めるときは, スキル`ui-mock`でモックを作り, 案を選んでもらってから決める. 元は`mock-src/`に置き, artifactは非公開で出す. 選んだ案とモックのリンクは決定事項に書き, 下の表に足す.

| ファイル | 中身 |
|---|---|
| `HISTORY.md` | `HANDOFF.md`から移した済んだ経緯 |
| `設計.md` | 何を作るか, 窓と操作, 確かめていないこと |
| `決定事項.md` | 決めたこと(F1〜) |
| `tools/check-hikidashi.sh`, `tools/hikidashi-upstream.tsv` | hikidashiから写したファイルの台帳と, 写した後のhikidashiの直しを出すスクリプト(F81) |
| `rustyfiles調査.md` | Rust製のファイルマネージャーrustyfiles(MIT)のうち, 棚で写せる, 真似できる部分 |
| `会話の記録.md` | 設計の壁打ち(hikidashiのセッションで行った分)から棚の部分だけを抜き出したもの. 決定の元になったユーザーの使い方と考え |
| `渡しの構想メモ.md` | ユーザーが別に壁打ちした元の構想(渡し). 一部は`設計.md`で置き換わった |
| `README.md` | 使う人向けの紹介と入れ方. 機能や動きを変えたら, マニュアルと一緒に同じ作業で直す |
| `manual-src/index.html` | マニュアルの元(正本). 編集はこれ. `tools/build-docs.sh`で`docs/manual.html`を作る(トレイの`Manual`と, GitHub Pagesで開くもの) |
| `site-src/index.html`, `demo-src/` | 紹介のページ(GitHub Pagesのトップ. `docs/index.html`)の元と, 中の動くデモ. `tools/build-docs.sh`で作る |
| `tools/make-demo.py` | READMEの動く画像(`docs/images/demo-*.webp`)を紹介のページのデモから作る. `uv run tools/make-demo.py`(4枚で数分. バックグラウンドで動かす) |
| `POSITIONING.md` | 棚の強み, 弱み, ほかの道具と比べた結果. README, マニュアル, 紹介のページの文はこれに合わせる |
| `check-src/index.html`, `tools/build-check.sh` | 実機の確認のページの元と, 1ファイルにするスクリプト(`out/check.html`). 確認(最新) https://claude.ai/artifact/3AwPkxtUqcL6qtsV1sD5M2 (slug `11957de2-fa4b-4978-a145-463708f4cb19`)をいつも出し直す. 作りはhikidashiの確認のページを写した |
| `mock-src/index.html` | 窓の形. https://claude.ai/artifact/2kVhbukWWGj7Tpe7JG3teZ (slug `0e2bcecb-8d85-408c-9f75-b7f29d0b038e`) |
| `mock-src/collect.html` | 集める, 送る(F14, F15). https://claude.ai/artifact/5Q57KTRhhcVmfQ15vJY8Mk (slug `239d318d-db2a-4b13-a2cf-d91d24922fb7`) |
| `mock-src/pocket.html` | ポケット(F20, F21). https://claude.ai/artifact/DarpukgFY5Jkz8Pd2i8JeZ (slug `65e7ea2a-6a21-4d81-bf42-3aff2aeb192e`) |
| `mock-src/keys.html` | キー(F24〜F27). https://claude.ai/artifact/RJh4nbxCheV7bkQv1NdV8r (slug `c4d3a9bc-b977-448a-b6b5-94dc4b141567`) |
| `mock-src/twopane.html` | 左右の欄と矢印. https://claude.ai/artifact/SNq3te3F9N4K7w8jU2YVa5 (slug `cd80b28a-df12-49e7-aa59-c35de5e4a936`) |
| `mock-src/copy.html` | コピーとポケット(進み具合, 同じ名前, ポケットの細部, 元に戻す). https://claude.ai/artifact/PEMfmwWPGoGE2xXktaS4WL (slug `b40674fb-a5ab-42c0-9840-5e74b19dfea9`) |
| `mock-src/list.html` | 一覧(列, 隠しファイル, Favoritesの足し方と並びと外し方, 右クリックの項目の選び方, 中身を出せないファイル). https://claude.ai/artifact/Wg9mwzx2wPUe8eAdk2u5GP (slug `f0506f99-92bd-45e5-9959-f68ac5217d9c`) |
| `mock-src/favs.html` | Favoritesの引き出し(ボタンで左に出す). https://claude.ai/artifact/ABPhNsDKouGMeLdCrY52o4 (slug `4a55ac32-4b95-45c5-a79c-b06b5b8a1483`) |
| `mock-src/window.html` | 起動と窓, 設定の画面. https://claude.ai/artifact/7GPVutfnA7sjHUEKue8Kov (slug `32bcda8b-88ce-4f30-b189-2f6ab172a211`) |
| `mock-src/browse.html` | 一覧の細部. 初版(並べ替え, フォルダーの位置, 日付, 外で増えたファイル, 絞り込みとフォルダー, Backspace. F85〜F92), 2回目(大量に来たとき. F93, F94)を経て, 通し(F85〜F94)に作り直した. 前の回はgitの履歴(89f2b3c, 6d17969). https://claude.ai/artifact/9ijxzj4pADYJ1qKmKrNTAe (slug `469d150d-b482-4295-b675-1b58a00fde6f`) |
| `mock-src/modes.html` | モードとFavorites(F37, F38). https://claude.ai/artifact/NX2YjiWBnWa9FGUWNbJWMJ (slug `ae412dae-7c72-4d6f-9a40-156a02dc2455`) |
| `mock-src/rest.html` | 3つ目の計画の前の残りの細部(右の窓を出したときのフォルダー, 右クリックのWindowsの項目の足し方, 簡易な中身の場所と範囲, hikidashiから入れたときの知らせの言葉. 案として置いたこと). https://claude.ai/artifact/BPV8c6rFJvh4yseaJ1npcN (slug `541f1601-89d6-42f1-9b98-469cfd80cb07`) |

## 決め方(hikidashi, wakudoriと同じ)

- 仕様を確かめるときは, 機能の名前ではなく「何を押すと何が起きるか」の具体例で聞く.
- 案を出して返事を待っている間に, ユーザーが事情を補足しても了承とは取らない. 補足に合わせて案を出し直し, また返事を待つ. 実装は「進めて」などの返事をもらってから始める(hikidashiで, 返事の前に実装してリリースまで進め, 方針が変わって作り直したことがある. hikidashiのK114, K115).
- セッションの終わりに, `会話の記録.md`の「セッションの記録」に1行足す(日付, 決めた番号, 何をしたか).
- 済んだ経緯が`HANDOFF.md`にたまったら, `HISTORY.md`に移す.

## 実装(hikidashiと同じ)

- ワークスペースは`crates/core`(`tana-core`. Windowsに依存しない部分)と`crates/app`(`tana`. Win32). テストは`cargo test -p tana-core`, Windows向けのビルドは`cargo build --target x86_64-pc-windows-gnu -p tana`(`PATH=$HOME/.cargo/bin:$PATH`). 配る形のexeは`tools/build-exe.sh`(`out/Tana.exe`と`out/SKK-JISYO.L`). 会社PCに渡すときは, その2つを`bin/`に写してcommitする(辞書は`Tana.exe`の隣から読む).
- e2eは`tests/e2e/e2e.ps1`と`.github/workflows/e2e.yml`. 作業ブランチ`wip/<内容>`をこのリポジトリにpushし, `gh workflow run e2e.yml -R maonthemoon/tana -f ref=wip/<内容> [-f cases=2,5,14]`で動かす. e2eで一覧の中身を見るため, 環境変数`TANA_E2E=1`のときだけログに`view:`の行を出す. ログは`%LOCALAPPDATA%\Tana\tana.log`.
- Win32に長さ0のスライスを渡さない(`DrawTextW`などに空の文字を渡すと, USER32の中で不正なアクセスになって落ちる. 2026-12-11にT4で起きた. hikidashiの`draw_text`は空なら戻る形で, 写すときにそれが落ちていた). hikidashiから写すときは, こうした守りの行を消さない.
- codex-loopの計画で依存を足す作業は, Codexがネットにつながらず取ってこられないので, `setup`か作業の前に`cargo fetch`する(T6で止まった).

- 開発はRaspberry Pi(Linux)で行う. Windowsでの動作確認は, 会社の環境に頼らないもの(画面, 操作, 日本語入力, 中身の表示, つながらない共有のパス)は自前のWindowsのPCで, 会社の環境でしか分からないもの(本物のBox, 会社のネットワークドライブ, 秘密度ラベル, Outlook/Teams, 会社の制限, 会社のファイルでの速さ)は会社PCで行う(F114).
- 自前のPCの確認: `tools/own-pc/run.sh [-Cases M,V,J,R,P,N]`で, `bin/Tana.exe`, 辞書, `docs/manual.html`, 見本のファイル(`tools/own-pc/make-fixtures.py`), `tests/e2e/own-check.ps1`を送り, ログインしている画面の側で動かして, 結果(判定と画像)を`~/.cache/tana-own-pc/runs/<日時>`に持ってくる. 画像は自分で見て判定する. `own-check.ps1`はPowerShell 5.1で動く書き方にする. つなぎ先は手元の`~/.config/own-pc.env`(公開のリポジトリにPCの名前を書かない). PCの事実(SSH, タスクスケジューラー, 拡大率など)はスキル`machines`. 確かめる間は, 自前のPCはログインしたままで画面をロックしない.
- 自前のPCで触ってよいもの: 作業用のフォルダー`%USERPROFILE%\sandbox\tana`, 棚の設定とログ(`%APPDATA%\Tana`, `%LOCALAPPDATA%\Tana`. 設定は始めに控えを取り, 終わったら戻す), 棚の起動. `Manual`で開いたマニュアルは, ブラウザーの使っている窓にタブで開くので閉じない(窓を閉じるとほかのタブも閉じる). 残ったタブはユーザーに伝える.
- 本体はRust + Win32. Raspberry Piで`x86_64-pc-windows-gnu`向けにクロスコンパイルする. 画面はGPUで描く仕組みを使わず, 入力欄(パスの欄, 絞り込みの欄, 名前の変更)はWindows標準のテキストボックスにする(日本語入力のため).
- 画面とOSに頼らない部分(並べ替え, 絞り込みの照合, パスの解釈, ポケットの中身の管理, 同じ名前のときの名前の付け方など)は, Windowsに依存しない別のクレートに分け, Raspberry Piの`cargo test`で確かめる.
- 依存を変えたら`THIRD-PARTY-NOTICES.txt`を作り直す(hikidashiの`tools/make-notices.py`と同じ形).
- 画面のデザインはhikidashi, wakudoriと同じ`anthropic-html`のライトテーマ. hikidashiの`crates/app`(Rust)とwakudori(C#)のコードは, 考え方や色の値を流用してよい(同じ作者, MIT).
- 実装は, 2つ以上の作業に分かれる大きさならcodex-loopを使うかを一言で提案する(モックと選んだ案を計画に入れる). 小さな直しは自分で行う.
- キーや画面の動きを変えたら, Actionsのe2e(スキル`windows-e2e`)に確認を足す. e2eで確かめたことと, 実機でしか確かめられないこと(会社PCの本物のフォルダー, Box, ネットワークドライブ, 速さ, 日本語入力, TeamsとOutlookへのドラッグ, 会社PCの制限)は分けて報告する.
- 実機での確認は, e2eが通ってから会社PCで行う. 渡すたびに確認のページ(`check-src/index.html`の`AREAS`を直し, `tools/build-check.sh`で作って, 上の表の確認(最新)に出し直す)を作り, 実機でしか分からないことだけを入れる(テストとe2eで確かめたことは初めに1行でまとめる). 一度OKになった項目は入れない.
- リリースの初めに, 前のリリースからの変更点がREADMEとマニュアルに書かれているかを確かめ, なければ書く. マニュアルと紹介のページの元を直したら`tools/build-docs.sh`を実行し, デモを直したら`uv run tools/make-demo.py`も実行して, できたファイルも一緒にcommitする(見出しに新しい文字を足したときも. 埋め込んだ書体にない文字が出るため).
- 人に配るまでは, このリポジトリだけで作る(F48). 作業ブランチもe2eもこのリポジトリに置く. このリポジトリは2026-12-11から公開なので, Actionsの枠は気にしなくてよい(F77). 会社PCはWindowsのgitでこのリポジトリをcloneし, `bin/Tana.exe`を`git pull`で受け取る(F84). 会社の人に配るときに, hikidashiと同じく`tana`(ソース, exe, README)と`tana-dev`(開発用の文書)に分け, ここを書き直す.
- クレートは`決定事項.md`のF83とF96のもの. それ以外を足すときは, 足す前にユーザーに確認する.

## hikidashiとの関係

- hikidashiの`hikidashi-core`をライブラリとして読み込む. 読み込み方は`決定事項.md`のF45. Raspberry Piでは, hikidashiを`~/project/work/hikidashi`にcloneしておく.
- hikidashiの`crates/app`などから写したファイルは, `tools/hikidashi-upstream.tsv`に1行足す(棚のパス, hikidashiのパス, 写した元の`main`と`wip/v1`のcommit. タブ区切り). 一部だけ写したときも元のファイルの単位で書く(F81).
- セッションの初めと, 会社PCに渡す前に`tools/check-hikidashi.sh`を実行する. 出たhikidashiのcommitは, 中身を見て棚に入れるか要らないかを決め, 入れたら(要らないと決めたときも)`tools/check-hikidashi.sh ack <棚のパス>`で印を進める. 要らないと決めた理由はcommitのメッセージに書く. hikidashi v1が`main`に入ったら`cargo update -p hikidashi-core`で取り込む(F78).
- hikidashiのコードや文書を直すときは, 先にhikidashiの`AGENTS.md`を読んで従う. hikidashiのv0.2系と`wip/v1`の作業に影響させない(ユーザーの指示).
- hikidashiから棚を呼ぶ形(ポケットへ入れる命令. F18)を変えるときは, hikidashiの文書も直す.

## 守ること

- 会社の情報(社名, 社内のホスト名, 人の名前など)を入れない. このリポジトリは公開なので, 入れると誰でも読める(F77).
- rustyfiles(MIT)のコードを写すときは, 著作権表示と許諾文を`THIRD-PARTY-NOTICES.txt`に入れる. 外から取ってきたコードは読むだけにし, 実行しない.
