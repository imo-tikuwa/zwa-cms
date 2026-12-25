# GitHub 連携

どのサイトも、GitHub のリポジトリを 1 つ持ちます。使い道は 2 つです。

- **テーマ**: リポジトリの `theme/` に置きます。アプリの「テーマ」画面で保存するたびにコミットされ、履歴が残ります（[テーマ](themes.md)）
- **予約投稿**: 公開日時を未来にした記事を、その日時を過ぎたら GitHub Actions が自動でサイトに公開します

記事・設定・画像はリポジトリには入りません（D1・R2 にあります）。

設定は、サイトを作った直後にアプリの画面で行います。GitHub の画面で行うのは、テンプレートからのリポジトリの作成と、トークンの作成の 2 つだけです。どちらもアプリのボタンから、入力済みのページが開きます。設定が済むまで、そのサイトの他の画面は開けません。

## 仕組み

```mermaid
flowchart LR
    D1[("D1（記事・設定）")]
    W["予約用の Worker<br>zwa-&lt;サイトID&gt;-schedule<br>5 分ごと"]
    A["GitHub Actions<br>zwa publish"]
    S["公開サイト<br>Cloudflare Workers"]
    W -. "公開日時を過ぎた記事があるか確認" .-> D1
    W -- "あれば起動（workflow_dispatch）" --> A
    A -- "公開" --> S
```

- 予約用の Worker は、前回の公開の後に公開日時を過ぎた記事があるかを D1 で確かめ、あれば GitHub の API でワークフローを起動します
- ワークフローはリポジトリをチェックアウトし、`zwa publish --theme theme`（アプリの「サイトに公開」と同じ処理）でサイトを公開します
- 一度も公開していないサイトでは、予約用の Worker は何もしません（予約投稿の仕組みが勝手にサイトを初公開しないように）。連携は公開の前でもできます

- 予約用の Worker は Cloudflare の Cron Trigger で動きます。無料プランでは Cron Trigger はアカウントあたり 5 つまでなので、予約投稿を使えるのは 5 サイトまでです
- GitHub Actions は公開が必要なときだけ動くので、Actions の時間はほとんど消費しません
- 予約の時刻から、公開されるまで数分（確認の間隔 5 分 ＋ 公開にかかる時間）遅れます
- 公開は同時に 1 つだけです。GitHub Actions が公開している間にアプリで「サイトに公開」を押すと、終わってからもう一度押すよう案内が出ます。逆に、アプリが公開している間はワークフローが待ちます

## 設定の手順

1. **リポジトリを作る**: アプリの「テンプレートからリポジトリを作る」で、テンプレートリポジトリ（[imo-tikuwa/zwa-cms-site-template](https://github.com/imo-tikuwa/zwa-cms-site-template)）からの作成ページが開きます。リポジトリ名（既定 `zwa-<サイトID>`）とプライベートが入力済みです
2. **トークンを作る**: アプリの「トークンを作る」で、名前・期限・権限が入力済みの作成ページが開きます。Repository access で、作ったリポジトリだけを選びます
3. **連携する**: トークンをアプリに貼り付けて「連携する」を押すと、アプリが次を行います
   - トークンでファイルを書き込めるか確かめる（Contents の権限）
   - GitHub Actions 用の Cloudflare トークンを作り、リポジトリの Actions のシークレットに設定する
   - 予約用の Worker を作り、トークンをそのシークレットとして保存する。Cron Trigger を設定する
   - トークンをこの PC のキーチェーンに保存する

別の PC で「既存のサイトに接続」したときは、その PC 用のトークンを作って登録します（GitHub のトークンは作ったときに一度しか表示されないため）。手順は同じで、名前に日付が付きます。

## 使うトークン

| トークン | 作る場所 | 権限 | 置き場所 |
|---|---|---|---|
| GitHub のトークン | GitHub（fine-grained token、サイトごと・PC ごとに 1 つ。そのサイトのリポジトリだけ、期限なし） | Contents / Actions / Secrets の Read and write | この PC のキーチェーンと、予約用の Worker のシークレット |
| GitHub Actions 用 | アプリが Cloudflare に作る（アカウント API トークン） | D1 / Workers R2 Storage / Workers Scripts の Edit（問い合わせフォームが有効なら Turnstile も） | リポジトリの Actions のシークレット |

- GitHub のトークンでできるのは、そのリポジトリのファイルの読み書き、ワークフローの起動、シークレットの上書きだけです。ワークフローのファイルの変更（Workflows の権限が要る）とシークレットの読み出しはできないため、漏れても Cloudflare のトークンは取り出せません
- GitHub のトークンは期限なしにします。期限が切れると、テーマの保存と予約投稿が止まります。削除したときや漏れたおそれがあるときは、「サイト情報」→「GitHub」の「トークンを作り直す」で登録し直します
- GitHub Actions 用の Cloudflare トークンをアプリが作るため、アプリで使っているユーザー API トークンに `Account · Account API Tokens · Edit` の権限が必要です

## リポジトリの中身

```
theme/                              テーマ（アプリの「テーマ」画面で保存するとコミットされます）
theme/README.md                     テーマの書き方
.github/workflows/zwa-publish.yml   公開のワークフロー（手動でも実行できます）
zwa-version                         ワークフローで使う zwa の版（例 v0.4.0）
README.md
```

Actions のシークレットは次の 3 つで、アプリが設定します。

| シークレット | 内容 |
|---|---|
| `CLOUDFLARE_API_TOKEN` | GitHub Actions 用の Cloudflare トークン |
| `CLOUDFLARE_ACCOUNT_ID` | Cloudflare のアカウント ID |
| `ZWA_SITE_ID` | サイト ID |

- 記事・画像はリポジトリには入りません（D1・R2 にあります）
- ワークフローは、`zwa-version` に書いた版の `zwa` を公開リポジトリの Releases から取得し、`.sha256` で照合してから使います。新しい版が出ても、`zwa-version` を変えるまでは前の版のままです。アプリの「サイト情報」→「GitHub」の「予約投稿で使う zwa」で新しい版にできます（`zwa-version` を書き換えるコミットを 1 つ作ります）。指定できるのは `v0.4.0` のような公式の版だけです
- 2026 年 12 月 25 日より前にテンプレートから作ったリポジトリのワークフローは、予約投稿のたびに `zwa` の開発中のコードをビルドします（10 分ほどかかります）。版を選べるようにするには、`.github/workflows/zwa-publish.yml` をテンプレートの新しい内容に置き換え、`zwa-version` を追加してください。アプリにはワークフローを書き換える権限がないため、GitHub の画面で行います
- `theme/` はクローンして好きなエディタで編集し、push しても構いません
- ワークフローは手を加えても構いません。ただしファイル名（`zwa-publish.yml`）は変えないでください（予約用の Worker がこの名前で起動します）
- 自分用に手を加えたリポジトリをテンプレートにして、次のサイトに使うこともできます。リポジトリの Settings → General で「Template repository」にチェックを入れ、そのテンプレートから作ったリポジトリを連携します

## サイトを削除したとき

「サイト情報」→「Cloudflare」の「サイトを削除」で、予約用の Worker と GitHub Actions 用の Cloudflare トークン、この PC の GitHub のトークンも削除します。GitHub のリポジトリとトークンは消えません。不要なら GitHub で削除してください。

## コマンドラインツール `zwa`

ワークフローの中で使っているコマンドです。手元でも使えます。

```text
zwa build   --site <サイトID> [--theme <テーマのフォルダ>] [--out <出力先>] [--drafts]   サイトを生成してフォルダに出力する
zwa publish --site <サイトID> [--theme <テーマのフォルダ>]                               生成して Cloudflare に公開する
```

`--theme` には、リポジトリの `theme/` を指定します。指定しないときは既定のテーマで生成します。

環境変数 `CLOUDFLARE_API_TOKEN`（D1 / Workers R2 Storage / Workers Scripts の Edit 権限）と `CLOUDFLARE_ACCOUNT_ID` が必要です。手元で試す場合は、Rust をインストールして `cargo install --path crates/zwa-cli` でインストールできます。
