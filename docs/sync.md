# DeskCal 同步说明（Xin 联动）

数据模型 `tasks.json`：`{version, tasks:[{id,title,date,time?,done,remind?,note,updated_at,deleted?}]}`。
合并规则：同 id 取 `updated_at` 大者；删除用 `deleted:true` 墓碑，不直接删行。

## 方式一：GitHub Gist（推荐，已实测）
1. 建 secret Gist，文件名为 `tasks.json`，内容 `{"version":1,"tasks":[]}`。
2. 电脑端 `deskcal.json`（与 exe 同目录）填：
   ```json
   {"sync":"gist","gist_id":"<gist id>","gist_token":"<你的token>","poll_secs":60,"layer":"bottom","dark":false,"motion":"full","tz_offset_min":480}
   ```
   token 只存本地配置，绝不进仓库；也可用环境变量 `DESKCAL_GIST_TOKEN` 代替。
   token 权限只需 gist。
3. 工具每 `poll_secs` 秒拉取→按 updated_at 合并→回推；本地勾选/添加也即时推送。

### Xin 侧写入（Gui 在聊天定待办后）
```bash
# 拉当前
gh api gists/<gist_id> --jq '.files["tasks.json"].content' > tasks.json
# 改 tasks.json：追加/修改任务，updated_at 用当前 unix 秒
# 推回
python3 - <<'PY'
import json,subprocess
content=open('tasks.json').read()
payload=json.dumps({"files":{"tasks.json":{"content":content}}})
subprocess.run(['gh','api','-X','PATCH','gists/<gist_id>','--input','-'],input=payload,text=True)
PY
```
电脑端一分钟内自动同步显示。2026-12-30 已实测：Xin 建 Gist 写「试同步待办」→ 模拟电脑端 `deskcal sync` 拉取成功。

## 方式二：WebDAV
`deskcal.json` 填 `{"sync":"webdav","webdav_url":"https://.../tasks.json","webdav_user":"...","webdav_pass":"..."}`，
工具 GET 拉取、PUT 推送，合并规则同上。Xin 侧用 curl 同样读写该 URL。

## 方式三：本地文件
`{"sync":"local"}`（默认），只用 exe 同目录 `tasks.json`，可用网盘同步该文件。
