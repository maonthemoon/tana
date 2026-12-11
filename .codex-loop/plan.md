# 計画: 棚の土台と一覧(1つ目の計画. 3つに分けて作る)
- name: tana-base
- base: main
- setup: PATH=$HOME/.cargo/bin:$PATH cargo fetch && PATH=$HOME/.cargo/bin:$PATH cargo test --no-run -p tana-core && PATH=$HOME/.cargo/bin:$PATH cargo build --target x86_64-pc-windows-gnu -p tana
- test: PATH=$HOME/.cargo/bin:$PATH cargo test -q -p tana-core && PATH=$HOME/.cargo/bin:$PATH cargo build -q --target x86_64-pc-windows-gnu -p tana
- max_rounds: 3
- e2e: E2E_FIELDS="cases={cases}" E2E_REF_INPUT=ref E2E_WORKFLOW_REF=main bash ~/.claude/skills/windows-e2e/scripts/remote-e2e.sh origin {branch} e2e.yml e2e
- e2e_test: none
- e2e_overlap: on
- model: fix=gpt-6-luna, confirm=gpt-6-luna

背景: 棚(Tana)は, Windowsのエクスプローラーの「フォルダーを開いて, 中を見て, 選んで何かする」部分を置き換える軽いファイルマネージャー(Rust + Win32). 何を作るかは`設計.md`, 決めたことは`決定事項.md`(F1〜F94. 番号で引く), 写す元の調査は`rustyfiles調査.md`. 実装は3つの計画に分ける: この計画(土台と一覧), 2つ目(ファイルの操作: クリップボード, 名前の変更, ごみ箱, コピーのエンジン, 同じ名前, 進み具合, 元に戻す, ドラッグ, 右クリック), 3つ目(右の窓とポケット, Favorites, 設定の画面, 簡易な中身, hikidashiとの連携, 配る準備). この計画では2つ目, 3つ目のものは作らない.

一覧の細部はモックで決めた: https://claude.ai/artifact/9ijxzj4pADYJ1qKmKrNTAe (元`mock-src/browse.html`. F85〜F94を11場面で通している). 窓の形と見た目は`mock-src/index.html`, `mock-src/list.html`, `mock-src/window.html`(色はhikidashiの`theme.rs`のLIGHT).

守るルール:
- `AGENTS.md`. コメントは日本語. 画面の文言は英語(F39).
- Windowsに依存しない判断(並べ方, 日付の書き方, 絞り込みの照合, パスの解釈, 選択, 戻る/進むの履歴, 変更の知らせのまとめ方, 見えている位置の計算など)は`crates/core`(`tana-core`)に置いて単体テストを書き, `crates/app`(`tana`. Win32)はつなぐだけにする. こちらはWindowsで動かせないので, 完了は`cargo test`, Windows向けのビルド, レビュー, e2eで確かめる.
- クレート: `windows`(0.62. 機能(features)は足してよい), `hikidashi-core`(済み), `notify`(T6)だけを足してよい(F83). `anyhow`, `log`, `parking_lot`, `crossbeam_channel`, `crc32fast`, `windows-registry`, `image`は足さず, 標準ライブラリか`windows`で書き換える. 依存を変えたら, hikidashiの`tools/make-notices.py`(/home/maon/project/work/hikidashi/tools/make-notices.py)をこのリポジトリの`tools/`に写して名前をTanaに直し, `THIRD-PARTY-NOTICES.txt`を作る(SKK-JISYO.L(GPL. `data/SKK-JISYO.L-COPYING.txt`)は別のファイルとして配る旨も書く).
- hikidashi(/home/maon/project/work/hikidashi. MIT. 同じ作者)の`crates/app/src/win/`のファイルは写して直してよい(F79). 写したら`tools/hikidashi-upstream.tsv`に1行足す(タブ区切り: 棚のパス, hikidashiのパス, `90eb73807021`, `6b6c58f31f0f`, メモ). 一部だけ写したときも元のファイルの単位で書く.
- rustyfiles(/home/maon/project/scratch/rustyfiles. MIT)は, `rustyfiles調査.md`で「写す」としたファイルを写して直してよい. 読むだけで, ビルドも実行もしない. 写したら, 著作権表示と許諾文(rustyfilesの`LICENSE`)を`THIRD-PARTY-NOTICES.txt`に入れる. 写すときに直すこと(`rustyfiles調査.md`に書いたもの. 例: パイプに`PIPE_REJECT_REMOTE_CLIENTS`)は直す.
- 会社の情報(社名, 社内のホスト名, 人の名前)を入れない.
- 文書(`設計.md`, `決定事項.md`, `会話の記録.md`, `HANDOFF.md`, `AGENTS.md`, `rustyfiles調査.md`, `mock-src/`)は読むだけで, 書き換えない(セッションの側で直す).
- ログは`%LOCALAPPDATA%\Tana\tana.log`(UTF-8. 1行に1件. 行の頭に`HH:MM:SS.mmm `). e2eが読むログの行は, 各作業の`内容`に書いた形を一字一句そのまま出す.
- e2eのテストは, このリポジトリの`tests/e2e/e2e.ps1`にCodexが書く(`e2e-lib.ps1`は`windows-e2e`スキルの道具. /home/maon/.claude/skills/windows-e2e/SKILL.md の「書き方」に従う). `param([string]$Exe, [string]$Cases = "")`, ケースは`Invoke-Case "1 起動" { ... }`の形で, 名前の最初の語が番号. Actionsのマシンは1024x768前後で毎回まっさら. テスト用のフォルダーは`$env:TEMP\tana-e2e\`の下に作る. 起動と`Downloads`(F72)は, テストでは環境変数`TANA_HOME_DIR`で開くフォルダーを差し替えられるようにする(下のT1).
- e2eで一覧の中身を確かめるため, 環境変数`TANA_E2E=1`のときだけ, 一覧の見え方が変わるたびに次の1行をログに出す(T4で作る. 一字一句): `view: <窓の番号> <フォルダーのパス> sort=<name|date>-<asc|desc> top=<画面の先頭の行の番号. 0から> sel=<選んでいる名前. 複数は | で区切る. なければ空> rows=<先頭から20件の名前を | で区切る>`. 窓の番号は開いた順に1から.
- `Cargo.toml`の版は0.1.0のまま. READMEとマニュアルはこの計画では書かない(3つ目の計画).

## T1: 窓の土台
- 内容:
  - `crates/app`: Win32の窓を1つ出すアプリ. hikidashiの`theme.rs`, `dark.rs`, `paint.rs`(描く部品), `util.rs`, `diag.rs`(ログ)を写して, 棚に要る分だけ残す. テーマはWindowsの設定(ライト/ダーク)に合わせる(F76の`Same as Windows`. 設定の画面は3つ目の計画).
  - 窓の形(`mock-src/list.html`の窓): 上にパスの欄(F38の位置. この作業では今のフォルダーのパスを出すだけの入力欄. Windows標準のEDIT. 日本語入力のため), その下に列の見出し(`Name`, `Modified`, `Size`. F63), 一覧の場所(この作業では空), 下に帯(状態の文言を出す). 窓の題は今のフォルダーの名前(Downloadsなら`Downloads`).
  - 新しい窓は, 毎回 900x600(論理ピクセル. DPIに合わせて広げる)で, カーソルのあるモニターの作業領域の中央に開く(F74). 作業領域より大きければ作業領域に収める.
  - 起動すると, Downloads(`FOLDERID_Downloads`)を開いた窓を1つ出す(F72. Favoritesの欄は3つ目の計画). 環境変数`TANA_HOME_DIR`があれば, Downloadsの代わりにそのフォルダーを開く(e2e用).
  - `Ctrl+W`で窓を閉じる. この作業では, 最後の窓を閉じたらアプリが終わる(トレイはT2).
  - ログ: 起動で`start: Tana <版> pid=<プロセスID>`, 窓を開いたら`window: open <窓の番号> <フォルダーのパス>`, 閉じたら`window: close <窓の番号>`.
  - `tests/e2e/e2e.ps1`を作る(上の守るルール). `tools/build-exe.sh`を作る(hikidashiの同名のファイルを元に: `cargo test`のあと`--release --target x86_64-pc-windows-gnu -p tana`でビルドし, `out/Tana.exe`と`out/SKK-JISYO.L`(`data/`から)を置く. `--remap-path-prefix`も同じく).
- 完了条件:
  - Windows向けのビルドが通る. `crates/core`に窓の位置の計算(作業領域, カーソルのモニター, 900x600を収める)の単体テスト.
- e2eで確かめること:
  - `TANA_HOME_DIR`をテスト用のフォルダー(`$env:TEMP\tana-e2e\home`)にして起動すると, 題がそのフォルダーの名前の窓が1つ出て, ログに`window: open 1 `とそのパスの行が出る. 窓の幅と高さは900x600前後(DPIが100%なので±20), 画面の中に収まっている. 画像を残す.
  - `Ctrl+W`で窓が閉じ, プロセスが終わる.
- e2eのケース: 1
- 状態: done

## T2: 1つだけ動く仕組み, トレイ, 窓を増やす
- 内容:
  - 棚のプロセスは1つだけ(rustyfilesの`single_instance.rs`, `handover.rs`を写す. 名前付きパイプに`PIPE_REJECT_REMOTE_CLIENTS`を付ける. パイプの名前はユーザーごとに分ける). 2つ目の`Tana.exe`は, 引数を動いている棚に渡して終わる.
  - 引数: `Tana.exe <フォルダーのパス>`でそのフォルダーを新しい窓で開く(F23. 開いている窓は切り替えない). 引数がなければ新しい窓でDownloads(T1と同じ). ファイルのパスなら, そのフォルダーを開いてファイルを選ぶ(F32の形. 既定のソフトでは開かない. 選ぶのはT4ができてからでよく, この作業ではフォルダーを開くだけ). `--pocket`は3つ目の計画で足すので, 知らない引数は無視してログに`args: ignored <引数>`.
  - タスクトレイ(rustyfilesの`tray.rs`. アイコンは仮の色の四角でよい): 窓をすべて閉じても棚は動き続ける(F31). トレイのアイコンを押すと, 最後に使った窓を前に出す. 窓がなければ新しい窓(F73). トレイの右クリックのメニューは`New window`と`Exit`(`Settings`は3つ目の計画). `Exit`で全部の窓を閉じて終わる.
  - `Ctrl+N`: 今のフォルダーを新しい窓で開く(F76). 位置はT1と同じ.
  - ログ: 2つ目の起動から受け取ったら`handover: <引数を空白でつないだもの>`, 終わるときに`exit`.
- 完了条件:
  - 引数の解釈(フォルダー, ファイル, 引数なし, 知らない引数)を`crates/core`で単体テスト. Windows向けのビルドが通る.
- e2eで確かめること:
  - 棚が動いているときに`Tana.exe <別のテスト用のフォルダー>`を起動すると, 2つ目のプロセスはすぐ終わり, 1つ目のプロセスに題がそのフォルダーの名前の窓が増える(窓は2つ. ログに`handover: `の行).
  - `Ctrl+N`で窓が1つ増える. `Ctrl+W`で全部の窓を閉じても, プロセスは残る.
  - もう一度`Tana.exe`を起動すると窓が出る.
- e2eのケース: 1, 2
- 状態: done

## T3: 一覧のモデル(Windowsに依存しない部分)
- 内容(`crates/core`だけ. 単体テストで確かめる):
  - 1件の項目: 名前, フォルダーか, 大きさ, 更新日時, 隠し属性, システム属性, オンライン専用か(属性`OFFLINE` 0x1000, `RECALL_ON_OPEN` 0x40000, `RECALL_ON_DATA_ACCESS` 0x400000のどれか).
  - 並べ方: 名前順(既定. F85)と更新日時順. 名前順はA→Z, 更新日時順は新しい順を初めの向きにし, 同じ並べ方をもう一度選ぶと逆(F87). 並べ方の切り替え(`Ctrl+S`. F86)は名前順と更新日時順を行き来し, 向きはそれぞれの初めの向きに戻す. フォルダーはどの並べ方でも先(F88). グループ分けはしない(F5). 名前の比べ方はエクスプローラーと同じ考え方(大文字小文字を区別しない, 数字は数として比べる: `報告2` < `報告10`). 並べ方はすべての窓, すべてのフォルダーで同じ(アプリ全体で1つ).
  - 日付の書き方(F89): 今年は`12/11 11:30`(月は0で埋めない, 日と時分は2桁), 去年より前は`2025/11/20`. 大きさ: フォルダーは空, ファイルは`86 KB`, `2.4 MB`, `1.1 GB`のように(1024で割る. KBは整数, MB以上は小数1桁. 1 KB未満は`1 KB`. 0バイトは`0 KB`).
  - 隠しファイル(F64): 隠し属性かシステム属性のものは, 隠しファイルを出す切り替えが切れていれば除く. 入っていれば出し, 薄く描く印を付ける.
  - 選択(F92): 1件を選ぶ, `Shift+↑/↓`と`Shift`+クリックで基点から範囲, `Ctrl`+クリックで足す/外す, `Ctrl+A`で全部, `Home`/`End`. 選んでいる名前は並べ替えや項目の増減のあとも保つ(なくなった名前は外す).
  - 戻る/進む/上の階層(F26, F92): 履歴(`Alt+←`/`Alt+→`)と, 上の階層へ移ったら今までいたフォルダーの名前を選ぶ. 欄が空のときの`Backspace`は上の階層と同じ. ドライブの根(`C:\`)と共有の根(`\\server\share`)より上へは行かない.
  - 絞り込み(F3, F91): 欄の文字で一覧を絞る. 名前に文字がそのまま(大文字小文字を区別しない)含まれるか, hikidashi-coreの`migemo::expand`で広げた語のどれかを含めば一致(辞書がなければそのままの一致だけ). スペースは空白として扱う(F3). フォルダーに入ったら絞り込みを消す(F91).
  - 変更の知らせのまとめ方(F93): 作った/消した/名前を変えた/書き換えたの知らせを受け取り, 150msまとめてから一覧に当てる. 1回にまとまった知らせが256件を超えたら, 当てずに「読み直す」を返す. 名前, 大きさ, 更新日時, 属性が変わらない知らせ(同期の状態の印だけの変化)は, 描き直しを求めない.
  - 見えている位置(F94): 選んでいる行(複数なら最初の行)より上に項目が増えたり減ったりしても, 選んでいる行の画面の中の高さが変わらないように, 画面の先頭の行の番号を直す. 選んでいる行がなければ先頭の行の番号を保つ. 範囲は0から(全部の行数 - 見える行数)まで.
- 完了条件:
  - 上のすべてに単体テスト(並べ方の4通りとフォルダー先, 数字の比べ方, 日付と大きさの書き方の境目, 隠しファイル, 選択の操作, 戻る/進む/上と根, 絞り込み(`mitsu`が`見積_ALPHA社_v3.xlsx`に合う. 辞書はテスト用の小さなSKKの文字列を`migemo::Dict::parse`で作る), 知らせのまとめ方(150ms, 256件, 変わらない知らせ), 見えている位置(上に40件増えたとき, 選んでいないとき, 範囲の端)).
- e2eのケース: なし
- 状態: done

## T4: 一覧を読む, 描く, キーで動く
- 内容:
  - 一覧を読む(rustyfilesの`rustyfiles調査.md`「一覧と, 固まらないこと」のとおり): `FindFirstFileExW`(`FindExInfoBasic`, `FIND_FIRST_EX_LARGE_FETCH`)を, フォルダーを開くたびに専用のスレッドで呼び, 512件ずつ画面のスレッドへ送る. 別のフォルダーへ移ったら取り消しの印を立て, 世代の番号が古い結果は捨てる. 400ms経っても1件も来なければ帯に`Loading…`. 読めなければ帯に理由(例: `Access denied`). 窓の操作はいつでも効く.
  - アイコン: hikidashiの`icons.rs`を写し, 拡張子から引く(ファイルを開かない). サムネイルは作らない.
  - 描く: 一覧は自分で描く(行の高さ28px相当. 列は名前, 更新日時(F89), 大きさ. 見出しは今の並べ方に`▲`/`▼`. 選んだ行は`mock-src/browse.html`と同じく地の色と左の細い線. 隠しファイルは薄い字). スクロール(ホイール, スクロールバー, `PageUp`/`PageDown`).
  - 操作(T3のモデルにつなぐ): `↑`/`↓`, `Shift`/`Ctrl`とクリック, `Shift+↑/↓`, `Ctrl+A`, `Home`/`End`. 見出しのクリックと`Ctrl+S`で並べ方(F86, F87). `Ctrl+H`で隠しファイル(F64. すべての窓で同じ). `Enter`かダブルクリック: フォルダーなら入る, ファイルなら既定のソフトで開く(`ShellExecuteExW`を使い捨てのスレッドで呼ぶ. 作業フォルダーは親. rustyfiles調査.mdの「開く」). `Alt+↑`, `Backspace`(欄が空のとき), `Alt+←`/`Alt+→`, マウスの戻る/進むのボタン. 帯に`<件数> items`と選んだ件数.
  - T2の引数でファイルのパスを渡されたら, そのファイルを選ぶ.
  - `TANA_E2E=1`のときの`view:`の行(上の守るルール)を, 一覧の中身, 並べ方, 選択, 先頭の行が変わるたびに出す(同じ内容なら出さない).
  - ログ: 読み終わったら`list: <窓の番号> <パス> <件数> items <かかったミリ秒>ms`.
- 完了条件:
  - Windows向けのビルドが通る. 読む処理のうち世代と取り消しの判断はテストできる形(`crates/core`か, 純粋な関数)にしてテスト.
- e2eで確かめること:
  - テスト用のフォルダーに, フォルダー2つ(`b_folder`, `a_folder`)と, 更新日時を決めたファイル(`report2.txt` 2026-12-10, `report10.txt` 2026-12-11, `memo.txt` 2025-11-20, 隠し属性の`hidden.txt`)を作って開くと, `view:`の`rows=`が`a_folder|b_folder|memo.txt|report2.txt|report10.txt`(名前順, フォルダー先, 数字は数として, 隠しファイルなし). `Ctrl+S`で`sort=date-desc`になり, `rows=`の先頭2件がフォルダー(順は問わない)で, その後が`report10.txt|report2.txt|memo.txt`(新しい順). `Ctrl+H`で`hidden.txt`が入る. 画像を残す.
  - `a_folder`を選んで`Enter`で入り, `Backspace`で戻ると`sel=a_folder`. `Alt+←`で`a_folder`に戻り, `Alt+→`で元に戻る.
  - `memo.txt`で`Enter`を押すと, 既定のソフト(メモ帳)が開く(`notepad`のプロセスか窓が出る. ケースの終わりに止める).
- e2eのケース: 1, 3, 4
- 状態: done

## T5: パスの欄と絞り込み
- 内容:
  - パスの欄(Windows標準のEDIT. 日本語入力のため): `Ctrl+L`でここへ移り全部を選ぶ. 打つか貼って`Enter`: フォルダーならそこへ移る. ファイルなら既定のソフトで開き, 一覧もそのファイルのフォルダーへ移ってファイルを選ぶ(F32). パスの整え方は, hikidashi-coreの`pathlike`(`clean`, `detect`)と, rustyfilesの`rf-core/src/addrcmd.rs`(`/`を`\`に, `%VAR%`の展開)を使う. 見つからなければ帯に`Not found: <パス>`で, 移らない. `Esc`で一覧へ戻り, 欄は今のフォルダーのパスに戻す.
  - パスの欄の`Tab`は補完(F40): rustyfilesの`rf-win/src/complete.rs`(フォルダーだけ, 前方一致, 最大8件を裏で探す)を写す. 候補を欄の下に出し, `Tab`で次の候補.
  - 絞り込み(F3): 一覧で文字を打ち始めると, 一覧の上に絞り込みの欄が出て, 打った文字で一覧を絞る(T3). 欄には`<出ている件数> of <全部の件数> · Esc clears`(モックのとおり). スペースも欄に入る. `↓`で一覧に戻り選べる(このときスペースは何もしない. 簡易な中身は3つ目の計画). `Backspace`は欄の文字を1文字消す(空になったら欄を閉じる). `Esc`で絞り込みを消す. フォルダーに入ったら消す(F91). 合うものがなければ`No items match "<文字>"`.
  - 辞書: `SKK-JISYO.L`(EUC-JP)を, exeと同じフォルダー, なければ`%LOCALAPPDATA%\Hikidashi\SKK-JISYO.L`(hikidashiが置いたもの)から, 起動の後に裏のスレッドで読む(hikidashiの`dict.rs`を写す. ネットから取ってくる処理は写さない). 読めるまでは, そのままの一致だけで絞る. ログ: 読めたら`dict: <語の数> words`, なければ`dict: not found`.
  - `TANA_E2E=1`のとき, 絞り込みの欄の文字が変わるたびに`filter: <窓の番号> "<文字>" <出ている件数>/<全部の件数>`.
- 完了条件:
  - パスの整え方(`"C:/a/b"`, 前後の空白と引用符, `%USERPROFILE%`の展開)の単体テスト. Windows向けのビルドが通る.
- e2eで確かめること:
  - `Ctrl+L`でテスト用のフォルダーの下の`a_folder`のパスを打って`Enter`で移る(`view:`のパス). `memo.txt`のパスを打って`Enter`で, メモ帳が開き, 一覧はそのフォルダーで`sel=memo.txt`.
  - テスト用のフォルダーに`見積_ALPHA社_v3.xlsx`(空のファイルでよい)も作っておき, 一覧で`mitsu`と打つと`filter:`の行が`"mitsu" 1/<全部>`で, `rows=見積_ALPHA社_v3.xlsx`(辞書はexeの隣にある). `Esc`で全部に戻る. `rep`で`report2.txt|report10.txt`.
- e2eのケース: 3, 5
- 状態: done

## T6: 固まらない読み方とフォルダーの監視
- 内容:
  - ネットワーク上のフォルダー(`\\server\…`と, 割り当てたドライブ): 一覧を取る前に, サーバーの445番と139番のポートに2秒以内につながるかを確かめ(rustyfilesの`netprobe.rs`), つながらなければ一覧を取らずに帯に`Can't reach <server>`. 結果は, つながれば60秒, つながらなければ5秒覚える. ログ: `net: unreachable <server>`.
  - 呼び出しが返らないことに備え, 時間を区切って別のスレッドで実行し時間切れならスレッドを捨てる小さな関数(rustyfilesの`within`)を使う. 画面のスレッドが1秒以上応答しなければログに`stuck: ui <ミリ秒>ms`(rustyfilesの`ui_watch.rs`).
  - Box(F52, F53, F71): Boxの根は`%LOCALAPPDATA%\Box\Box\data`の下の`sync_root_folder.txt`, なければ`%USERPROFILE%\Box`(Box Driveのデータのフォルダーがあるとき)で決め, パスが根の下ならBoxと見る(Boxのフォルダーには問い合わせない. hikidashiの`crates/app/src/win/indexer.rs`の`box_dir`, `box_skip_dir`と同じ考え方. 設定の`box_dir`は3つ目の計画). 根が空ならオフラインと見て, Boxのフォルダーを開いたら一覧を出さずに帯に`Box is offline`(F53. `sync.db`も読まない). オンラインなら, Box Driveの索引(`sync.db`の写し. hikidashi-coreの`boxdrive`)で名前をすぐ出し, 裏で直接読んで更新日時と大きさを埋める(F71). オンライン専用のファイルは属性で見分け, 中を読まない.
  - フォルダーの監視(F90, F93, F94): `notify`クレートを足し(F83), 開いているフォルダーの変化を受け取って, T3のまとめ方で一覧に当てる(入った行は少し光らせる. モックのとおり1.6秒で消える). 256件を超えたら読み直す. ネットワーク上のフォルダーは監視せず, 棚で操作したあとに読み直す(この計画では`F5`で読み直す). `F5`はどのフォルダーでも読み直す. 選んでいる行の画面の中の高さを保つ(F94). 棚は知らせ(画面の右下の吹き出し)を出さない(F93). ログ: 当てたら`watch: <窓の番号> +<増えた数> -<減った数> ~<変わった数>`, 読み直したら`watch: <窓の番号> reread`.
- 完了条件:
  - Boxの根の決め方とパスがBoxか(根との前方一致. 大文字小文字を区別しない)の単体テスト. ネットワークのパスからサーバー名を取り出す単体テスト. Windows向けのビルドが通る. `THIRD-PARTY-NOTICES.txt`に`notify`とその依存が入る.
- e2eで確かめること:
  - 一覧を開いたまま, ほかのプロセス(PowerShell)でファイルを1つ作ると, 2秒以内に`view:`の`rows=`に入る(ログに`watch: `の行). `report2.txt`を選んでおき, `aaa_000.txt`〜`aaa_039.txt`の40件を作ると, 全部が一覧に入り(`<件数> items`), `sel=report2.txt`のまま`top=`が増える(選んでいる行の高さを保つ). 300件を一度に作ると`watch: <番号> reread`.
  - パスの欄に`\\192.0.2.1\share`(つながらない例のアドレス)を打って`Enter`すると, 3秒以内に帯が`Can't reach 192.0.2.1`になり(ログに`net: unreachable 192.0.2.1`), その間も`Ctrl+L`で欄へ移れる(窓が固まらない).
- e2eのケース: 3, 6, 7
- 状態: done
