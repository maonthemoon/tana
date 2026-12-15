# 棚(Tana)

Windows用の軽いファイルマネージャー. エクスプローラーの「フォルダーを開いて, 中を見て, 選んで何かする」部分を置き換えます. ランチャーのhikidashiと同じ作者の兄弟アプリです.

<a href="https://maonthemoon.github.io/tana/">
  <picture>
    <source media="(max-width: 767px) and (prefers-color-scheme: dark)" srcset="docs/images/demo-narrow-dark.webp">
    <source media="(max-width: 767px)" srcset="docs/images/demo-narrow-light.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/demo-dark.webp">
    <img src="docs/images/demo-light.webp" alt="棚の動くデモ: ローマ字で絞り込み, オフラインのBox, Spaceで中身, 右の窓, ポケット">
  </picture>
</a>

[紹介のページ](https://maonthemoon.github.io/tana/)(5つの場面を選んで見られます) | [マニュアル](https://maonthemoon.github.io/tana/manual.html)

エクスプローラーは, Box Driveやネットワークドライブのフォルダーを開くと, 通信を待って固まることがあります. 棚はフォルダーを窓とは別のスレッドで読むので, つながらない場所を開いても窓の操作は止まりません. つながらないネットワークドライブは2秒で「接続できません」と出し, オフラインのBoxのフォルダーは`Box is offline`と出します.

## できること

- ファイル名を打って絞り込む. hikidashiと同じローマ字の照合で, `mitsu`と打てば「見積」の付くファイルが残ります.
- 窓の右にもう1つのフォルダーを出し, 左右の間でコピー, 移動する(`Tab`で出し, `Ctrl+→`/`Ctrl+←`で送る).
- 別々のフォルダーにあるファイルをポケット(右の窓に出す, 集めたファイルの一覧)に入れておき, 最後に1つのフォルダーへまとめてコピーか移動する. 入れたときはファイルを動かさず, 場所を覚えるだけ(`Ctrl+P`で入れる).
- `Space`で, Excel, PowerPoint, PDF, 画像の中身を窓の上に出す.
- コピー, 移動, 名前の変更, ごみ箱へ移す操作を, `Ctrl+Z`で何回でも戻す.
- よく使うフォルダーをFavorites(エクスプローラーのクイックアクセスにあたる一覧)に登録して開く(`Ctrl+D`で足し, `Ctrl+L`で出す).
- 右クリックのメニューには, 棚の操作と, 設定で選んだWindowsの項目(秘密度ラベルなど)だけを出す.
- ファイルをメールやTeamsへドラッグして添付する. hikidashiの検索結果から, 棚の窓を開かずにポケットへ入れる.

作らないもの: サムネイル, ZIPの中を見る, ネットワーク上のPCの一覧, Outlookの添付をドラッグで取り込む. これらはエクスプローラーを使ってください.

## インストール

64ビットのWindowsで動きます. インストールと管理者権限は要りません.

```sh
git clone https://github.com/maonthemoon/tana.git
```

cloneしたフォルダーの`bin\Tana.exe`を起動します. ダウンロードのフォルダーが開き, タスクトレイに棚のアイコンが出ます. 新しい版は`git pull`で受け取ります(動いている棚は, トレイのアイコンを右クリックして`Exit`で止めてから).

`bin\SKK-JISYO.L`は, ローマ字で漢字やかなのファイル名を探すための辞書です. `Tana.exe`と同じフォルダーに置いてください. ない場合は, hikidashiの辞書(`%LOCALAPPDATA%\Hikidashi\SKK-JISYO.L`)を使います. どちらもなければ, ローマ字で漢字やかなの名前は探せません.

## 使い方

キーと操作の全部は[マニュアル](https://maonthemoon.github.io/tana/manual.html)にあります. 同じものがcloneしたフォルダーの`docs\manual.html`にあり, トレイのアイコンを右クリックして`Manual`を選ぶと開きます.

| したいこと | 操作 |
|---|---|
| フォルダーを開く | パスの欄にパスを貼って`Enter`. `Tana.exe <パス>`でも開く |
| ファイルを開く | 選んで`Enter`(既定のソフトで開く) |
| 名前で絞り込む | 一覧で文字を打ち始める |
| 中身を見る | `Space` |
| 右にフォルダーを出す | `Tab` |
| ポケットに入れる, 貼る | `Ctrl+P`で入れ, 貼る先のフォルダーで`Ctrl+Shift+V` |
| 元に戻す | `Ctrl+Z` |

## 設定

タスクトレイのアイコンを右クリックして`Settings`を選ぶと, 設定の画面が開きます. テーマ, 設定の画面の言語, Windowsの起動時に始めるか, Favorites, 右クリックに出すWindowsの項目, Boxのフォルダーの場所を変えられます. 設定は`%APPDATA%\Tana\config.toml`に書かれます.

## ライセンス

MITライセンスです(`LICENSE`). 使っているライブラリの著作権表示と許諾文は`THIRD-PARTY-NOTICES.txt`にあります.
