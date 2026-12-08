# rustyfilesの調査(棚の参考)

rustyfiles(https://github.com/gelenmedya/rustyfiles)は, Rustで書かれたWindows向けのファイルマネージャー. MITライセンス(Copyright (c) 2026 Özer Güzel (gelenmedya)). 2026-12-08にcommit `0426584`を読んだ. 下のパスはこのリポジトリの中のパス.

## 棚から見た全体像

- 画面はGPUI(GPUで描く仕組み)なので, `crates/rf-app`の画面のコードは棚では使えない. 考え方だけを真似る.
- Windowsとやり取りする部分は`crates/rf-win`にまとまっていて, 画面に依存しない. `windows`クレートの版はhikidashiと同じ0.62. このため, 多くのファイルはほぼそのまま写せる.
- 写すときは, MITの著作権表示と許諾文を`THIRD-PARTY-NOTICES.txt`に入れる. 写したファイルが使う外部のクレート(`notify`, `zip`, `roxmltree`, `image`など)は, hikidashiの決まりにより, 足す前にユーザーに確認する.
- rustyfilesの決まり(`AGENTS.md`)の1つは「画面の処理を待たせない. ディスク, シェル, ネットワークの呼び出しは裏で行い, 遅い部分や壊れた部分がほかを止めない」. これは棚のF36と同じ考え方.

## 機能ごとの参考

### 一覧と, 固まらないこと(F36)

| rustyfilesの作り | 場所 | 棚での使い方 |
|---|---|---|
| 一覧は`FindFirstFileExW`(`FindExInfoBasic`, `FIND_FIRST_EX_LARGE_FETCH`). フォルダーを開くたびに専用のスレッドを1本作り, 512件ずつ画面へ送る. 後から別のフォルダーへ移ったら, 取り消しの印を立て, 世代の番号が古い結果は捨てる. 呼び出しが止まったスレッドは捨てる | `rf-win/src/listing.rs`, `rf-app/src/folder_view.rs` 2298-2302, 2725-2775 | `list_dir`, `stat_entry`は写す. 流れは`PostMessage`で同じ形にする |
| ネットワーク上のパスは, 一覧を取る前に, サーバーの445番と139番のポートへ2秒以内につながるかを確かめる. つながらなければ「サーバーが応答しません」と出し, 一覧を取らない. 結果は, つながれば60秒, つながらなければ5秒覚える. Windows自身のSMBの待ちは約21秒以上 | `rf-win/src/netprobe.rs` | 丸ごと写す. オフラインのネットワークドライブで固まらない仕組みの中心 |
| ドライブの一覧は, ドライブごとに別のスレッドで情報を読み, ネットワークドライブは400msで待つのをやめる | `rf-win/src/drives.rs` 122-176 | 写す |
| 400ms経っても1件も来なければ「読み込み中」を出す | `folder_view.rs` 2338-2347 | 真似る |
| 時間を区切って別のスレッドで実行し, 時間切れならスレッドを捨てる小さな関数`within` | `folder_view.rs` 10136-10144 | 写す |
| 画面のスレッドが1秒以上応答しなければ記録する見張り | `rf-win/src/ui_watch.rs` | 写す(遅くなった場所を探すのに使う) |
| フォルダーの変更の監視(`notify`クレート, 150msまとめる, 256件を超えたら全部読み直す). ネットワーク上のフォルダーでは通知を信用せず, 自分の操作のあとに読み直す | `rf-win/src/watch.rs` | 写す(`notify`は新しい依存) |

### クラウドのファイル(Box Drive)

- オンライン専用のファイルは, 一覧を取るときに一緒に返る属性(`OFFLINE` 0x1000, `RECALL_ON_OPEN` 0x40000, `RECALL_ON_DATA_ACCESS` 0x400000)で見分ける. 見分けたファイルには, 縮小画像, プレビュー, プロパティの読み込みを一切しない(`rf-core/src/entry.rs` 12-15, `rf-app/src/preview.rs`). 棚の簡易な中身(Space)も, これに当たれば読まずに「オンライン専用」と出す. ただし, rustyfilesのDirectLook(Spaceの窓)は読んでしまう(先頭16KBを読むのでダウンロードが始まる).
- 同期するフォルダー(Box, OneDriveなど)の一覧は, レジストリの`SyncRootManager`から読む(`rf-win/src/syncroots.rs`. テストにBoxの例がある). 棚では, Boxのフォルダーかどうかを見分け, 一覧をBox Driveの索引から出すかを決めるのに使える.
- Box Driveの索引(`sync.db`)を読む仕組みはない. 棚の独自の部分.
- 未確認: Box Driveのオンライン専用のファイルに, 上の属性が付くか. 会社PCで確かめる.

### ファイルを開く(F32, F42)

- `ShellExecuteExW`(既定の動作, `SEE_MASK_INVOKEIDLIST|SEE_MASK_NOASYNC|SEE_MASK_FLAG_NO_UI`, 作業フォルダーは親フォルダー)を, 使い捨てのスレッドで呼ぶ. explorer.exeは通らない. 関連付けがない種類は「プログラムから開く」の画面を出す(`rf-win/src/shell.rs` 44-199). 写す.
- オンライン専用のファイルを開く間も, 使い捨てのスレッドで待つだけなので画面は止まらない. 進み具合は出さない.

### 右クリックのメニュー(F44)

- シェルの処理(メニュー, プロパティ, シェル拡張)は, 専用のスレッド1本(STA)にまとめる. 答えを待つ時間に上限を付けて呼べる(`rf-win/src/sta.rs`). 写す.
- メニューは, 自前の項目をすぐ出し, Windowsの項目は裏で読み込んで後から差し込む. マウスを350ms置いた時点で準備を始め, 30秒使い回す(`rf-app/src/ctx_menu.rs` 65-306). 考え方を真似る.
- 項目を外すのは「外す一覧」で行う. このため, シェル拡張は全部読み込んでから捨てていて, 読み込みの遅さは残る. 棚は逆に「出す一覧」にしたい(F44).
  - レジストリに書かれた項目(自作のソフトの項目の多く)は, メニューを作らずに`ShellExecuteExW`の`lpVerb`で直接実行できる(`shell.rs`, `fileactions.rs` 45-57の`has_verb`). 拡張を読み込まないので速い.
  - MIPの秘密度ラベルのような, COMで作られた拡張だけを読み込んで実行する方法は, rustyfilesにはない. 棚で作るなら, その拡張だけを作って初期化し, 項目を出させることになる. 未確認.
- 行儀の悪い拡張がアンロードされて落ちるのを防ぐ`extpin.rs`(99行)は写す.
- Windows 11の新しいメニューの項目(パッケージのアプリが足すもの)の読み方は`rf-win/src/pkgverbs.rs`.

### ドラッグとクリップボード(F7, F43)

- 外へのドラッグは, `SHCreateDataObject`でWindowsにデータを作らせ, 専用のスレッドで`SHDoDragDrop`する(`rf-win/src/dnd.rs` 24-202). 写す. OutlookやTeams向けの特別な処理はない. 新しいTeamsとOutlookで受け取れるかは, 未確認のまま.
- 中へのドロップの受け口はGPUIの側にあるので, 棚では`RegisterDragDrop`と`IDropTarget`を自分で書く. Outlookの添付のような, ファイルの実体がないドロップを一時フォルダーに書き出す処理は`rf-app/src/vfiles.rs`(F7では作らないと決めたが, 参考になる).
- クリップボードは`CF_HDROP`, `Preferred DropEffect`, `Shell IDList Array`を書く. 開けないときは15ms間隔で10回まで試し直す(`rf-win/src/clipboard.rs`). 写す.

### コピー, 移動, 同じ名前のとき(F19, F28, F30, F41)

- 自前のエンジン(`rf-win/src/fastcopy.rs`, 2047行). `CopyFile2`を複数のスレッドで呼び, 同時に扱う数はディスクの種類(HDD 1, ネットワーク 2, SSD 4〜16)で決める. 同じボリュームの中の移動は名前の付け替えだけ.
- 同じ名前のファイルは, 先に全部を数えてから, まとめて1回聞く. 答えは「置き換える, 飛ばす, 両方残す(`名前 (2).拡張子`), 別の名前」. 置き換えは一時ファイルにコピーしてから差し替えるので, 途中で失敗しても元のファイルは消えない.
- 移動は, コピーしたあと確かめ(最低でもサイズと更新日時), 確かめられたファイルだけ元を消す. コピー元とコピー先が同じ実体なら何もしない.
- 棚では, 初めはWindowsのファイル操作の部品(`IFileOperation`. rustyfilesの`rf-win/src/fileops.rs`がそのまま使える)にする案と, `fastcopy.rs`を写す案がある. `fastcopy.rs`は依存するファイル(`journal.rs`, `fastdelete.rs`, `drives.rs`など)も一緒に写す必要がある. 決めていない.
- 使用中で消せないとき, 使っているプログラムを示す仕組み(Restart Manager. `rf-win/src/lockers.rs`)は写す.
- 速いごみ箱(`rf-win/src/fastrecycle.rs`)は, Windowsが文書にしていない形式を直接書くので, 棚では使わない.
- 元に戻す(`rf-app/src/undo.rs`)は, 置き換えたコピーを元に戻しても上書きされたファイルが戻らない欠点がある. 棚で作るなら避ける.

### ポケット(F30, F31)

- rustyfilesの「Shelf」がほぼ同じ考え方. パスだけを覚え, アプリが動いている間だけ持つ(`rf-core/src/shelf.rs`, 76行. 写す).
- 違い: Shelfは窓ごと(棚はアプリ全体で1つ. F21). Shelfは移動を始めた時点で中身を全部消す. 棚は, 移動に成功したものだけ外すか, 移動先のパスに書き換える.
- Shelfには, コマンドラインから入れる入口がない. 棚はhikidashiから入れる(F18).

### 簡易な中身(F6)

| 種類 | rustyfilesの作り | 棚での使い方 |
|---|---|---|
| PDF | `Windows.Data.Pdf`で描く(`rf-win/src/look/pdf.rs`, 151行) | 写す |
| xlsx | 自前で読む. sharedStrings, ふりがなを除く, 500行×40列で打ち切り(`rf-win/src/docs/mod.rs` 302-386) | 写して直す. シートを番号で決めているので, 関係のファイル(rels)から引くように直す. 日付が数のまま出るので, 書式を見て直す |
| pptx | スライドの文字を集めるだけ. 縮小画像は使っていない | 縮小画像(`docProps/thumbnail.jpeg`)を出す部分は自分で作る. `rf-win/src/design.rs` 67-140の, zipの中の画像を読む部分を使える |
| 画像 | WICで縮小して読む(`rf-win/src/look/decode.rs` 223-251, `rf-win/src/pane_picture.rs`) | 写す |
| CSV | 文字コードはUTF-8だけで, Shift_JISは文字化けする | 使うなら文字コードの判定を足す |
| 暗号化(MIP) | 対策はない | 自分で作る. 暗号化されたOfficeのファイルは中に`EncryptedPackage`がある形式なので, それを見て「暗号化されています」と出す |

- Spaceの窓は別のプロセス(`directlook.exe`)で, 起動直後に先に立ち上げておき, 最初のSpaceで待たない. 窓は焦点を取らずに出すので, ↑↓はファイルの一覧にそのまま届く. 考え方を真似る.

### 常駐, hikidashiからの呼び出し(F18, F20, F31)

- タスクトレイ(`rf-win/src/tray.rs`), 1つしか起動しない仕組みと名前付きパイプでの受け渡し(`rf-win/src/single_instance.rs`, `rf-win/src/handover.rs`)を写す. hikidashiからの「ポケットへ入れる」は, パイプで送る1行の命令として作れる.
- 写すときに直すこと: パイプを作るときに`PIPE_REJECT_REMOTE_CLIENTS`を付ける(rustyfilesは付けていない).

### パスの欄とFavorites(F32, F38, F40)

- 打ったパスの整え方(`/`を`\`に, `%VAR%`の展開など. `rf-core/src/addrcmd.rs`, `rf-app/src/workspace.rs` 6938-6990)と, `Tab`の補完(フォルダーだけ, 前方一致, 最大8件を裏で探す. `rf-win/src/complete.rs`)を写す.
- 絞り込みの点数の付け方(`rf-app/src/command_palette.rs` 222-247, `folder_history.rs` 159-181)は, Favoritesの絞り込みに使える.
- ファイルのパスを打ったら開いて選ぶ(F32)のは, rustyfilesにはない.

### キー

- rustyfilesでは, 向かいの面へのコピーが`Shift+F5`, 移動が`Shift+F6`, 面の切り替えが`F6`, `Tab`は欄の間の移動. 棚は`Ctrl+→`/`Ctrl+←`と`Tab`(F40, F41)で, 違う.
- キーの割り当てを設定ファイルで変えられる仕組み(割り当てたら既定のキーを外す, 文字のキーは入力欄では効かせない)は真似できる.

## 棚の決定への影響

- F36(オフラインで固まらない)の作り方は, `netprobe.rs`と`within`で具体的になった. `設計.md`の「オフラインで固まらないために」の案はこれに置き換えられる.
- コピーのエンジン(Windowsの部品か, `fastcopy.rs`を写すか)は, まだ決めていない.
- 写すと新しく要るクレート(`notify`, `zip`, `roxmltree`など)は, 足す前にユーザーに確認する.
