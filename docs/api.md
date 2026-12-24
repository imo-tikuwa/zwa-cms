# ローカル API（zwa serve）

`zwa serve` は、アプリを使わずにサイトを操作するためのローカルの HTTP API です。同じ PC で動くスクリプトや AI エージェントから使う想定です。作成中のため、内容は変わることがあります。

## 起動と接続

```
zwa serve [--idle-minutes <分>] [--config-dir <フォルダ>] [--runtime-dir <フォルダ>]
```

- 127.0.0.1 のランダムなポートで待ち受けます。外部からは接続できません
- 起動するたびにトークンを作り、ポートと一緒に接続情報のファイルに書きます。クライアントはこのファイルを読んで接続します
- 1 ユーザーにつき 1 つしか起動できません。2 つ目はエラーで終わります
- 常駐はしません。`--idle-minutes`（既定 30 分）のあいだリクエストがなければ終了し、接続情報のファイルを消します。`0` を指定すると自動では終了しません
  - 処理中のリクエスト（公開など）がある間は、時間を数えません
  - `GET /v1/health` は数えません。定期的に呼んでも、終了を妨げません
  - プレビューのページが開かれると、数え直します

接続情報のファイル `serve.json`（本人だけが読める権限で作ります）:

```json
{ "url": "http://127.0.0.1:41234/", "port": 41234, "token": "…", "pid": 1234 }
```

リクエストには `Authorization: Bearer <token>` を付けます。

## フォルダ

| 用途 | 環境変数 | 既定 |
|---|---|---|
| 設定（サイト一覧・資格情報） | `ZWA_CONFIG_DIR` | `$XDG_CONFIG_HOME/zwa`、なければ `~/.config/zwa` |
| 接続情報・ロック | `ZWA_RUNTIME_DIR` | `$XDG_RUNTIME_DIR/zwa`、なければ `$XDG_STATE_HOME/zwa`、なければ `~/.local/state/zwa` |
| キャッシュ | `ZWA_CACHE_DIR` | `$XDG_CACHE_HOME/zwa`、なければ `~/.cache/zwa` |
| ビルド結果・公開の確認 | `ZWA_DATA_DIR` | `$XDG_DATA_HOME/zwa`、なければ `~/.local/share/zwa` |

`--config-dir` と `--runtime-dir` は環境変数より優先します。

設定のフォルダには次の 2 つを置きます。

- `settings.json`: 登録済みのサイト。アプリの設定ファイルと同じ形式です
- `secrets.json`: 資格情報。本人だけが読める権限（`chmod 600`）でないと読みません。変更は再起動しなくても次のリクエストから使われます

```json
{
  "cloudflare": { "kind": "api_token", "token": "…" },
  "github": { "<D1 データベース ID>": "github_pat_…" }
}
```

Cloudflare のトークンには、アプリと同じく D1・Workers R2 Storage・Workers Scripts の Edit の権限が必要です。問い合わせフォームを使うサイトでは Turnstile の Edit も要ります。GitHub のトークンは、テーマの読み書きに使います。

この 2 つは、次の「アプリから受け取る」の手順で作るのがおすすめです。手で置くときは、アプリで使っているトークンを流用せず、専用のトークンを作ってください。

## アプリから受け取る

アプリの「アプリの設定」→「外部ツール連携」で「接続」を作ると、選んだサイトの一覧と、その接続のためだけのトークンを、外部ツールの環境に渡せます。

- Cloudflare: アプリがアカウント API トークンを作ります。権限は D1・Workers R2 Storage・Workers Scripts の Edit で、問い合わせフォームを使うサイトがあれば Turnstile の Edit も付けます。アカウント API トークンはアカウント全体が対象なので、同じアカウントの他のサイトにも技術的には届きます
- GitHub: サイトごとに fine-grained token を作って、アプリに貼ります。リポジトリはそのサイトのものだけ、権限は Contents の Read and write だけ、期限は 1 年です

渡す内容は外部ツールの環境の公開鍵で暗号化するので、チャットなどで送っても中身は読まれません。

1. 外部ツールの環境で `zwa config request` を実行します。公開鍵が標準出力に、確認コードが標準エラー出力に出ます。秘密鍵は設定のフォルダの `connection-key.json`（0600）に保存され、24 時間で使えなくなります
2. 公開鍵をアプリの「外部ツールの環境の鍵」に貼り、アプリに出る確認コードが同じか確かめてから「接続を作る」を押します
3. アプリが出した文字列を、外部ツールの環境で標準入力から渡します。引数では受け取りません（プロセスの一覧やシェルの履歴に残るため）

```
zwa config import < connection.txt
```

取り込むと、`settings.json` のサイト一覧と `secrets.json` を丸ごと置き換え、秘密鍵を消します。1 つの環境に置ける接続は 1 つで、前の接続のトークンは残りません。同じ文字列は二度取り込めず、作ってから 24 時間たったものも取り込めません。`--config-dir` で設定のフォルダを変えられます。

接続を削除すると、アプリは Cloudflare のトークンを削除します。GitHub のトークンは GitHub の設定画面で削除してください。

## エラー

失敗したときは、HTTP のステータスと次の JSON を返します。`error` はアプリの画面と同じ文面です。

```json
{ "error": "サイト foo は登録されていません", "code": "invalid" }
```

| code | ステータス | 意味 |
|---|---|---|
| `unauthorized` | 401 | トークンがない、または違う |
| `not_found` | 404 | そのような API はない |
| `invalid` | 400 | 入力が正しくない、サイトが登録されていない、記事が他で更新されたなど |
| `credentials` | 503 | `secrets.json` がない、読めない、権限が広すぎる |
| `upstream` | 502 | Cloudflare や GitHub との通信に失敗した |
| `plan_not_found` | 404 | その plan_id はない |
| `plan_expired` | 410 | plan_id の期限が切れた |
| `plan_used` | 409 | plan_id はもう公開に使われた |
| `plan_other_site` | 400 | plan_id が別のサイトのもの |
| `plan_stale` | 409 | 確認した後に記事・設定・テーマが変わった |
| `publish_running` | 409 | そのサイトはこのサーバーから公開している最中 |
| `internal` | 500 | その他 |

`plan_` で始まるもの（`plan_other_site` を除く）は、もう一度 `publish/plan` からやり直します。

## エンドポイント

`{site}` はサイト ID です（Cloudflare のリソース名 `zwa-<サイト ID>` の部分）。入力と出力の項目は、アプリが使うものと同じです。

### 全体

- `GET /v1/health`: `{"version": "…"}`
- `GET /v1/sites`: 登録済みのサイトの `[{id, title}]`
- `GET /v1/theme/defaults`: 既定のテーマのファイル（`content` は Base64）

### 記事・固定ページ

- `GET /v1/sites/{site}/posts?type=post`（固定ページは `type=page`）
- `GET /v1/sites/{site}/posts/{id}`
- `POST /v1/sites/{site}/posts`: 作成
- `PUT /v1/sites/{site}/posts/{id}`: 更新。`updated_at` には読み込んだときの値を入れます。その後にアプリなどで更新されていたら保存しません
- `DELETE /v1/sites/{site}/posts/{id}?updated_at=…`: 削除。`updated_at` には読み込んだときの値を入れます。ない、または違うときは削除しません（ID の取り違えを防ぐため）

作成・更新は `{post, redirects: {added, removed}}` を返します。公開中の記事の URL が変わったときは、アプリの編集画面と同じく古い URL からの 301 リダイレクトを追加します。追加しないときは `?forward=false` を付けます。

### カテゴリー・タグ・著者・リダイレクト・フォーム

`categories`・`tags`・`authors`・`redirects`・`forms` で同じ形です。

- `GET /v1/sites/{site}/<種類>`
- `POST /v1/sites/{site}/<種類>`: 作成。リダイレクト以外は `{id}` を返します
- `PUT /v1/sites/{site}/<種類>/{id}`
- `DELETE /v1/sites/{site}/<種類>/{id}`

問い合わせ:

- `GET /v1/sites/{site}/forms/{id}/submissions?unread=true&keyword=…&from=…&to=…&limit=50`: 新しい順。`{items, total}`
- `PATCH /v1/sites/{site}/submissions/{id}`: `{"read": true}` で既読
- `DELETE /v1/sites/{site}/submissions/{id}`

問い合わせフォームの有効・無効と、Basic 認証の設定はアプリで行います。

### サイト設定

- `GET /v1/sites/{site}/settings`: 設定画面とデザイン設定の項目
- `PUT /v1/sites/{site}/settings`: 渡した項目だけを変えます。例 `{"site.title": "…"}`

### メディア

- `GET /v1/sites/{site}/media`
- `POST /v1/sites/{site}/media`: 本文がファイルそのもの。`X-Filename` にファイル名（パーセントエンコード）、`Content-Type` に種類。25MB まで。同じファイルは登録済みのものを返します
- `PATCH /v1/sites/{site}/media/{id}`: `{"alt_text": "…", "caption": "…"}`
- `DELETE /v1/sites/{site}/media/{id}`

### テーマ

サイトの GitHub リポジトリの `theme/` です。

- `GET /v1/sites/{site}/theme`: `{head, files: [{path, content}]}`（`content` は Base64）
- `PUT /v1/sites/{site}/theme`: `{"base": "<head>", "changes": [{"path": "style.css", "content": "<Base64>"}], "message": "…"}`。`content` を `null` にすると削除。1 回で 1 コミットになり、`{commit}` を返します。読み込んだ後に GitHub の `theme/` が変わっていたら保存しません

### プレビューと公開

- `POST /v1/sites/{site}/preview`: 下書きも含めてビルドし、`{url, files, warnings}` を返します。プレビューは 127.0.0.1 の別のポートで配信し、次のビルドで開いているページを読み込み直します。`_redirects` の転送も効きます
- `GET /v1/sites/{site}/publish/status`: まだサイトに出ていない変更
- `POST /v1/sites/{site}/publish/plan`: 公開の確認（dry-run）。サイトは変わりません
- `POST /v1/sites/{site}/publish`: `{"plan_id": "…"}` で公開

公開は 2 段階です。

1. `publish/plan` で、公開したときに送るものを実際にビルドします。返す `plan_id` は、そのビルドの内容（全ファイルと、Basic 認証・フォームの設定）に結び付いています
2. 内容を確認したら、`plan_id` を付けて `publish` を呼びます。もう一度ビルドして、確認したときと同じならそのまま公開します。記事・設定・テーマのどれかが変わっていて内容が違えば、何も送らずに `plan_stale` を返します

`publish` は公開が終わるまで応答を返しません。途中で接続が切れても公開は最後まで続き、`zwa serve` も公開が終わるまで終了しません。どうなったかは `publish/status` の `job` で確かめます:

```json
{
  "published_at": "…", "pending": [], "settings_changed": false,
  "job": {
    "plan_id": "…", "state": "running", "started_at": 1766500000, "finished_at": null,
    "progress": { "stage": "ファイルを送っています", "done": 12, "total": 40 },
    "result": null, "error": null
  }
}
```

`state` は `running`・`done`・`failed` のどれかです。`done` なら `result` に `publish` の応答と同じもの、`failed` なら `error` にエラーの応答と同じ `{error, code}` が入ります。`job` はこのサーバーから最後に始めた公開で、`zwa serve` を起動し直すと消えます。その場合は `published_at` で公開されたかを確かめます。

`lock` は、そのサイトの公開のロックです。誰かが公開している間（このサーバー・アプリ・GitHub Actions のどれでも）だけ `{"by": "cli", "since": "…", "expires_at": "…"}` が入り、ほかは `null` です。`by` は `app`・`github-actions`・`cli`（`zwa serve` を含む）。公開の途中で `zwa serve` が落ちると、ロックは `expires_at`（取ってから 30 分後）まで残り、その間の `publish` はエラーになります。`job` がなく `lock` の `by` が `cli` なら、落ちた公開のロックが残っていると考えて、`expires_at` を過ぎてからやり直してください。公開の日時（`published_at`）は Cloudflare への送信が終わった後に記録するので、それが進んでいなければ公開は終わっていません（送信だけ終わっていた場合も、もう一度公開して問題ありません）。公開中に同じサイトの `publish` を呼ぶと `publish_running` を返します。

`plan_id` は 24 時間有効で、1 回の公開にだけ使えます。保存先はデータのフォルダなので、無操作で `zwa serve` が終了した後に起動し直しても使えます。期限が切れたら `plan_expired` を返します。

`publish/plan` の応答:

```json
{
  "plan_id": "…",
  "expires_at": 1766500000,
  "files": 66,
  "warnings": [],
  "status": { "published_at": "…", "pending": [{"id": 1, "type": "post", "title": "…"}], "settings_changed": false }
}
```

`expires_at` は Unix 時間（秒）です。

`changes` は、前回の公開と比べて変わるものです。`pages` はページ（URL のパス）、`files` は画像・CSS・フィードなどのファイルで、それぞれ `added`・`changed`・`removed` の一覧（100 件まで）と `counts`（全件数）を持ちます。ほかに `search_index`（検索の索引）・`redirects`・`headers`・`worker`（Basic 認証や問い合わせフォームの切り替え）が変わるかを true/false で返し、`since` は比べた公開の日時です。記事を 1 つ変えても、一覧のページやカテゴリーのページなども変わります。前回の公開の記録がないとき（このバージョンでまだ公開していない、または GitHub Actions の古い `zwa` で公開された後）は `null` です。

```json
"changes": {
  "since": "2026-12-23T13:52:39Z",
  "pages": { "added": ["/posts/new/"], "changed": ["/", "/posts/a/"], "removed": [], "counts": { "added": 1, "changed": 2, "removed": 0 } },
  "files": { "added": [], "changed": [], "removed": [], "counts": { "added": 0, "changed": 0, "removed": 0 } },
  "search_index": true, "redirects": false, "headers": false, "worker": false
}
```

## アプリを開いているとき

`zwa serve` で記事・設定・メディアなどを変えたり公開したりすると、D1 の settings の `zwa.external_change` に、接続の名前と何をしたかを記録します。そのサイトをアプリで開いていると、アプリは 30 秒ごとにこれを読みます。変更があれば、「読み込み直す」を押すまで閉じられないダイアログを出し、公開中はその旨を表示します。公開と保存のぶつかりは、これとは別に公開のロックと `updated_at` で防ぎます。
