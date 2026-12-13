# 棚の強み(紹介文の土台. 下書き)

2026-12-13に, ほかのファイルマネージャーと中身を見る道具の公式の説明と比べて整理した(hikidashiの`dev/POSITIONING.md`と同じ考え方). README, マニュアル, 紹介のページはこれに合わせる. **読み手は, Windowsで日本語の仕事をしていて, エクスプローラーが遅い, 固まると感じている人**. hikidashiを使っている人なら, 連携も強みになる.

状態: 強みと順番, 見出しはユーザーの回答待ち. **会社PCで確かめていないこと(確認のページの結果待ち)は, 結果が出るまで強みの文に入れない.**

## 強み(訴える順の案)

| 順 | 強み | 比べた相手の公式の説明 | 根拠と状態 |
|---|---|---|---|
| 1 | ローマ字のまま, フォルダーの中の日本語のファイルを絞り込める. 一覧で打ち始めるだけで絞り込み(`mitsu`で「見積」), 辞書は同梱で設定は要らない | 打つと絞り込むのはOneCommander, Directory Opus(設定が要る), XYplorer(設定が要る), Total Commander(`Ctrl+S`), Tablacus(アドオン)にある. ローマ字(Migemo)は, あふw(DLLと辞書を別に入れる. 絞り込みではなくカーソルが動く)とTablacus(アドオン)だけ. エクスプローラー, Files, OneCommander, Opus, XYplorer, TCは記載なし | F3. hikidashiの照合を使う. e2eで確認済み. 会社PCの日本語のファイルでは確認待ち(確認のページのJ4) |
| 2 | Boxやネットワークドライブで固まらない. つながらない共有は2秒で「接続できません」, オフラインのBoxは`Box is offline`と出してすぐ戻る. Boxの名前は索引からすぐ出す. オンライン専用のファイルは中を読まない(ダウンロードを始めない) | Opus(ネットワークを自動で読まない設定), XYplorer(割り当てドライブを待たない設定など), TC(5秒のタイムアウト, オンライン専用を読まない)に工夫の記載がある. Boxについて書いた製品はない. エクスプローラーは記載なし | F36, F52, F53, F71. 作った理由そのもの. **会社PCで確認待ち(B1, B2, N1〜N3). 結果が出るまで強みの文に入れない** |
| 3 | `Space`で中身(Excelのシート, PDFのページ, PowerPoint, 画像). 本体だけで, Officeのプレビューの部品を使わずに自分で読む. 暗号化やオンライン専用のファイルは, 出せない理由と`Enter`で開けることを出す | Spaceで本体のプレビューを出すのはOneCommander(Word, Excel. Store版は不可). エクスプローラー, Filesは, PowerToys PeekかQuickLookを別に入れる. Peekは遅いという報告がある(#49787, #27226). Opus, XYplorer, TCはプレビューハンドラー次第. 秘密度ラベルの暗号化を書いた製品はない | F6, F69, F102, F103. e2eで確認済み. 速さと会社のファイルでの見え方は確認待ち(P3, E1, B4) |
| 4 | ポケット: あちこちのフォルダーのファイルを集め, 最後に1か所へまとめてコピーか移動. hikidashiの検索結果からも, 棚を開かずに入れられる | 集める機能はOpus(File Collections), XYplorer(Paper Folders, Drop Stacks), X-Finder(クリップフォルダ), Tablacus(アドオン)にある. **集めること自体は独自ではない**. ランチャーの検索結果から入れられるのは記載なし | F14, F18, F29, F30. e2eで確認済み |
| 5 | 右クリックは, 棚の操作と自分で選んだWindowsの項目(秘密度ラベルなど)だけ. 全部の項目を読まないので早く出る(見込み) | Opusに同じ機能(Windowsの項目を隠して個別に戻す)がある. XYplorerはまとめて隠すだけ | F44, F75, F101. 速さは確認待ち(P4) |

- 安心材料(強みではなく「試すのも, やめるのも簡単」に置く): exe 1つ(約4.5MB)と辞書, インストール・管理者権限なし, 無料. 比べた相手では, Opus(AUD 89), XYplorer($34.95から), TC(42 EUR), OneCommanderの業務利用(Pro $30), Files(Store版¥787)が有料. `Cargo.toml`はMITだが, リポジトリにLICENSEのファイルがない(hikidashiはMITのLICENSEがある). 公開の前に足す.
- 強みにしない(どれかにある): 2画面と`Ctrl+→`でのコピー, 何回でも戻せる`Ctrl+Z`, Favorites, ダークモード, ドラッグ, 同じ名前のときにまとめて聞く画面.

## 弱み(隠さず書くもの)

- 絞り込むのは今のフォルダーの中だけ. 下のフォルダーまでは探さない(探すのはhikidashiやEverythingの役目).
- タブがない(新しい窓で開く). サムネイル, ZIPの中, FTP, 一括の名前の変更, ネットワーク上のPCの一覧がない.
- 画面の表記は英語(設定の画面とトレイのメニューは日本語にできる).
- 署名がない. 自動更新がない. Windowsだけ.
- 会社PCの本物のBox, ネットワークドライブ, 日本語入力では, まだ確かめていない(2026-12-13時点).

## 比べた結果(公式の説明と公開されたソース. 2026-12-13に確かめた. 「記載なし」は「できない」ではない. 実機では比べていない)

| | 打つと絞り込み / ローマ字 | 固まらない工夫 | 集めてまとめて貼る | Spaceで中身 | 戻す | 右クリックを選ぶ | 料金 |
|---|---|---|---|---|---|---|---|
| エクスプローラー(26H2) | 記載なし / 記載なし | 記載なし | 記載なし | Peekが要る | ある | 記載なし | 付属 |
| Files 4.4 | 打つと移動(ソース) / 記載なし | 4.3, 4.4で固まる不具合を修正 | 開発版だけShelf | QuickLookなどが要る | ある | 一部 | Store¥787 |
| OneCommander 3.108 | ある / 記載なし | V4ベータで改善 | 記載なし | ある(Word, Excel) | V4ベータ | 記載なし | 業務はPro $30 |
| Directory Opus 13.25 | 設定で / 記載なし | 自動で読まない設定 | File Collections | プラグイン次第 | 10件, ログは全部 | ある | AUD 89 |
| XYplorer 27.20 | 設定で / 記載なし | 待たない設定など | Paper Folders | ハンドラー次第 | 100件 | まとめて隠す | $34.95から |
| Total Commander 11.58 | `Ctrl+S` / 外部DLLの仕組みだけ | 5秒で打ち切りなど | 記載なし | ハンドラー次第 | 記載なし | 記載なし | 42 EUR |
| あふw 1.67 | カーソルが動く / Migemo(別に入れる) | 記載なし | 記載なし | ない | 記載なし | 記載なし | 無料 |
| Tablacus 26.10.13 | アドオン / アドオン | 記載なし | アドオン | アドオン(QuickLook) | 記載なし | アドオン | 無料 |
| X-Finder 13(2020年でサポート終了) | ない / 記載なし | 記載なし | クリップフォルダ | ない | `Exec:Undo` | 記載なし | 無料 |
| Q-Dir 12.88 | 記載なし / 記載なし | 記載なし | 記載なし | 画像など | 名前の変更だけ | 記載なし | 無料 |

中身を見る道具: PowerToys Peek(0.102. Officeはプレビューハンドラー. 遅いという報告#49787, #27226), QuickLook(4.6.0. Officeは組み込みのハンドラーかプラグイン), Seer(4.9.2. 有料$15.99から. クラウドのファイルを読むか選べる). どれも秘密度ラベルの記載はない.

出どころ(主なもの): エクスプローラー https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec , Files https://files.community/docs/features/command-palette , OneCommander https://onecommander.com/help2/Shortcutkeys.html , Opus https://docs.dopus.com/doku.php?id=basic_concepts:virtual_file_system:file_collections , https://docs.dopus.com/doku.php?id=preferences:preferences_categories:miscellaneous:shell_extensions , XYplorer https://www.xyplorer.com/download/XYplorer64Help.pdf , TC https://www.ghisler.com/history.txt , あふw https://afxw.sakura.ne.jp/ (配布zipの`AFXW.TXT`), Tablacus https://tablacus.github.io/wiki/addons/filterbar.html , X-Finder https://www.eonet.ne.jp/~gakana/xf.html , Q-Dir https://www.softwareok.com/?seite=Freeware/Q-Dir , Peek https://learn.microsoft.com/en-us/windows/powertoys/peek , QuickLook https://github.com/QL-Win/QuickLook/wiki/File-Managers , Seer https://www.1218.io/seer/release-note/

## 書き方の決まり(hikidashiと同じ)

- 「唯一」「初」「最軽量」と書かない.
- 相手の悪口は書かない. 相手の名前は「こういう人にはこちらが向く」という文にだけ出す. 比べる表は公開しない(「記載なし」は実機で確かめていないため).
- 具体例で書く(何を打つと何が出るか). 例の名前は架空のもの.
- 半年ほどたったら, 比べた表を確かめ直す.
