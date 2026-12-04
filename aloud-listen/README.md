# Aloud · listen module（Time Machine / Parallel Lives）

听歌能力模块的第一版落地：本机 SQLite 账本和 `/v1/listen` 接口。按已批准的《Aloud 第一版工程设计方案》第 3、6 节实现。统一 GitHub 仓库就绪后并入，不单独建远程仓。

硬约束：不走非官方接口；不把流媒体送进自建引擎；对照与「播一场」只编排队列 / `listenAction`，不出声。讲解层第一版不虚构流媒体段落时间戳。

## 运行

```bash
cd /workspace/aloud-listen
python3 -m unittest tests/test_listen.py
python3 -m aloud_listen --db data/listen.db --port 8787
```

默认只监听 `127.0.0.1`。时区按 Asia/Shanghai 记日。

## 接口

- `POST /v1/listen/events/scrobble` — 官方壳 / 文件引擎回调。有效收听：连续听到 ≥30 秒，或达到时长 50%（先到者）。失败不得让播放中断。
- `GET /v1/listen/stats?workId=` 或 `?fileId=` — 给 Wesley 合拍搭档用的有效次数和最近时间。
- `GET /v1/listen/time-machine/years|months|days`，`GET .../days/{date}`，`GET .../works/{workId}/relationship`
- `POST /v1/listen/time-machine/days/{date}/play-taste` — 只返回可进官方壳的队列；没有则 `NO_OFFICIAL_PLAYABLE`
- `GET /v1/listen/parallel-lives?recordingId=` 或 `?workId=`，可选 `layer=official|file`、`deckA`、`deckB`
- `GET /v1/listen/recordings/{id}`，`POST .../link-file`
- `POST /v1/listen/official-import` — 仅写入来源为「官方记录」的条目，不覆盖本应用记下的；等官方目录确认后再接 Hayden 的导入

官方目录未接入时，Parallel Lives 展示本机已见过的录音。Hayden 的搜索端口可挂到 `CatalogPort`，不会改走非官方接口。
