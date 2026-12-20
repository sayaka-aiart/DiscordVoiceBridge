# 個別音声を受信する

1. ミキサーで目的の参加者の **WebSocket** をオンにします。OBS の枠は不要です。音声認識や保存の目的を伝え、同意を得た人だけを選びます。
2. ZIP の展開先で PowerShell を開き、次を実行します。テスト音は声と判定されない場合があるため、まずは全フレームを受け取ります。

```powershell
.\app\node.exe .\examples\receive.js --continuous
```

3. イベントと音声のピーク値が表示されます。Ctrl+C で受信を終了します。特定の人の発話だけを受信するには次の ID を置き換えます。

```powershell
.\app\node.exe .\examples\receive.js 123456789012345678
```

サンプルは音声を保存しません。認識モデルは別途用意し、receive.js の pcm を話者ごとに渡します。自動音量調整前の入力を使う場合は --raw を付けます。

## 接続

ローカル PC 専用です。既定のポートは設定画面の番号 + 1 です。変更時はサンプルの環境変数 BRIDGE_AUDIO_URL に接続先を指定できます。認証はありません。同じ PC の他のアプリも受信できます。外部へのポート転送は避けてください。別サイトのブラウザーからの接続は許可していません。

- GET http://127.0.0.1:47832/v1/status はバージョン、音声形式、購読中の接続数 clients、出力人数 streams を返します。
- GET http://127.0.0.1:47832/v1/participants は WebSocket が有効な参加者だけを participants 配列で返します。各要素は streamId、userId（文字列）、displayName、speaking です。両 API は読み取り専用です。
- ws://127.0.0.1:47832/audio に接続し、hello の後に次の JSON をテキストで送信します。

```json
{"action":"subscribe","users":["all"],"vad":true,"source":"adjusted"}
```

users には all または Discord ID の文字列を最大64個指定します。all には後からオンにした人も含まれます。再送で条件を置き換えます。vad は既定で true、source は既定で adjusted（音量調整後）、raw で調整前です。解除は `{"action":"unsubscribe"}` です。最大16接続で、受信が大幅に遅れた接続は切断します。再接続時は再購読してください。

## イベントと音声

テキストの event で処理を分けます。subscribed に現在の participants が入り、その後は stream_start と stream_end が出力の開始・停止を示します。再開時は新しい streamId が割り当てられます。解除の応答は unsubscribed、不正な要求には error が返ります。

WebRTC VAD は音量調整前の音で判定します。speech_start の直後に、発話前の最大10フレーム（200 ms）と発話音声が順に届きます。preRollFrames は先行分の長さ、sequence は検出位置です。発話途中から購読した場合は resumed が true で、先行分はありません。無声判定が300 ms続くか、受信が約360 ms途切れるか、出力を止めると speech_end が届きます。短い相づちや環境音では誤判定があり得ます。

vad が false の場合は受信した音声をすべて一度ずつ送り、発話イベントも通知します。先行分は再送しません。Discord から届かない期間の無音補完はありません。

バイナリは1メッセージ664バイト、リトルエンディアンです。

|開始バイト|型|内容|
|---:|---|---|
|0|uint32|streamId|
|4|uint32|sequence（0始まり、無声除外中も進む）|
|8|uint64|Discord ID。JavaScript では BigInt から文字列へ変換|
|16|uint64|受信時刻（Unix ミリ秒）|
|24|int16 × 320|16 kHz モノラル PCM、20 ms|

Python では `struct.unpack_from("<IIQQ", data)` でヘッダーを読み、`data[24:]` を認識器に渡せます。複数人の音声は交互に届くため、streamId ごとに独立したバッファーを使います。
