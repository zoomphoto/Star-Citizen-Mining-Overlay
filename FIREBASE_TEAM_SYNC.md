# Firebase Team Tracking Setup Guide (\$0/month Spark Free Tier)

SC Overlay's **Team Tracking & POI Broadcast** feature uses **Firebase Realtime Database (RTDB)** over lightweight HTTPS REST + Server-Sent Events (SSE) streaming — **not** Cloud Firestore.

You bake your Firebase details into your compiled binary via a **gitignored local file (`firebase.local.env`)** or **GitHub Actions Secrets** — so **nothing sensitive is ever pushed to GitHub**, and your teammates never have to configure Firebase at all! They just open the **📡 Team** tab, turn on **Team Tracking**, and enter a **4-digit channel code** (e.g. `4829`).

---

## Why Realtime Database Stays \$0/Month

| Metric | Firebase Spark Free Tier | Typical 5-Pilot Squad (4 hrs/day, 30 days/mo) |
| :--- | :--- | :--- |
| **Database Operations** | **Unlimited** (no per-read/write fees) | ~200K/mo (**\$0**) |
| **Download Bandwidth** | **10 GB / month** | **~55 MB / month** (< 0.6% of free tier) |
| **Storage** | **1 GB** | **< 200 KB** (auto-pruned to 200 latest pts/pilot) |
| **Simultaneous Connections** | **100 concurrent pilots** | 5 concurrent pilots |

---

## One-Time Owner Setup (~3 minutes)

### 1. Create a Free Firebase Project
1. Go to [https://console.firebase.google.com/](https://console.firebase.google.com/).
2. Click **Add project** (keep it on the **Spark — Free** plan; no credit card required).
3. Disable Google Analytics (not needed) and click **Create project**.

### 2. Enable Realtime Database
1. Go to **Build → Realtime Database → Create Database**, choose your closest region, and start in **Locked mode**.
2. Copy your database URL from the top of the Data tab:
   ```text
   https://your-project-name-default-rtdb.firebaseio.com
   ```

### 3. Enable Anonymous Authentication *(Recommended)*
1. Go to **Build → Authentication → Get started → Sign-in method → Anonymous → Enable → Save**.
2. Open **⚙ Project settings → General**, scroll to **Your apps** (register a Web app if none exists), and copy your **Web API Key**.

### 4. Publish Security Rules
Go to **Build → Realtime Database → Rules** and paste (also copyable from the **📡 Team** tab → **Advanced**):

```json
{
  "rules": {
    "teams": {
      ".read": false,
      ".write": false,
      "$roomId": {
        ".read": "auth != null",
        ".write": "auth != null",
        "members": {
          "$memberId": {
            "name": { ".validate": "newData.isString() && newData.val().length <= 32" },
            "color": { ".validate": "newData.isString() && newData.val().length <= 16" }
          }
        },
        "pois": {
          "$poiId": {
            "name": { ".validate": "newData.isString() && newData.val().length <= 80" }
          }
        }
      }
    }
  }
}
```
Click **Publish**. Listing `/teams` is blocked (`.read: false`), and only authenticated clients on the exact 4-digit channel can read/write that channel.

---

## Baking Config Into Builds Without Committing Secrets

### Option A: Local Release Build (`firebase.local.env` — gitignored!)
1. Copy [`firebase.local.env.example`](firebase.local.env.example) to `firebase.local.env` in the repo root (`firebase.local.env` is listed in `.gitignore` and will **never** be committed to Git).
2. Fill in your two values:
   ```env
   SC_OVERLAY_FIREBASE_URL=https://your-project-name-default-rtdb.firebaseio.com
   SC_OVERLAY_FIREBASE_API_KEY=your-firebase-web-api-key
   ```
3. Build:
   ```powershell
   cargo build --release
   ```
   `crates/iris-core/build.rs` automatically embeds both values into `sc-overlay.exe` / `sc-overlay`.

### Option B: GitHub Actions Release Builds (GitHub Secrets)
1. In your GitHub repo, open **Settings → Secrets and variables → Actions → New repository secret**.
2. Add two secrets:
   - `SC_OVERLAY_FIREBASE_URL`
   - `SC_OVERLAY_FIREBASE_API_KEY`
3. Every workflow run in `.github/workflows/ci.yml` automatically embeds them into the Windows & Linux release binaries without ever storing them in source code.

---

## For Your Squad (Zero-Config 4-Digit Channel)

1. Launch SC Overlay and open the **📡 Team** tab.
2. Check **Enable Team Tracking** (you'll see **✓ Built-In Server Ready**).
3. Enter a shared **4-digit Channel Code** (e.g. `4829`) — or click **🎲 Random** and **📋 Copy** to share it in Discord.
4. Set your **Callsign** and **Trail Color**, then click **📡 Join Channel**.
5. Everyone on the same 4-digit channel immediately sees each other's breadcrumbs on the minimap and receives **High-Priority POI broadcasts** (`Alt+Shift+B`) live on screen!
