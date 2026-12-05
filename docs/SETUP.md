# Moving the project to another machine (MacBook)

You end up with the same folder layout as `F:\Workstation\download-manager` on the Windows PC.

## 1. On the Windows PC: push this repo once

You only need to do this once.

1. Create an **empty private repository** on GitHub, for example `my-download-manager`. Do not add a README or a .gitignore.
2. Push to it:

```powershell
cd F:\Workstation\download-manager\my-download-manager
git remote add origin https://github.com/<your-user>/my-download-manager.git
git push -u origin main
```

## 2. On the MacBook: install the basics

```bash
xcode-select --install          # git + Apple build tools
# optional but recommended: Homebrew, then
brew install gh                 # GitHub CLI, for signing in to private repos
gh auth login
```

You'll need Claude Code, signed in with the same account. The Rust and Node toolchains are installed later, in Phase 1 (see [plan/BUILD.md](plan/BUILD.md)).

## 3. On the MacBook: recreate the workspace

This uses the same layout: `~/Workstation/download-manager` mirrors `F:\Workstation\download-manager`.

```bash
mkdir -p ~/Workstation/download-manager
cd ~/Workstation/download-manager

# our repo (same folder name as on Windows)
git clone https://github.com/<your-user>/my-download-manager.git my-download-manager

# the 6 reference repos, next to it, at the exact commits we studied
cd my-download-manager
bash scripts/clone-references.sh
```

You should end up with:

```
~/Workstation/download-manager/
  Motrix/
  ab-download-manager/
  miserdownloadmanager-naimbh/
  misterdownloadmanager/
  my-download-manager/
  prism-download-manager/
  video-downloader/
```

If you prefer to run the clones by hand, use these commands from `~/Workstation/download-manager`:

```bash
git clone https://github.com/FortoGraphy/prism-download-manager.git prism-download-manager
git clone https://github.com/agalwood/Motrix.git Motrix
git clone https://github.com/amir1376/ab-download-manager.git ab-download-manager
git clone https://github.com/anefzaoui/misterdownloadmanager.git misterdownloadmanager
git clone https://github.com/naimbh/misterdownloadmanager.git miserdownloadmanager-naimbh
git clone https://github.com/norjon17/video-downloader.git video-downloader
```

Note that the naimbh fork goes into the folder `miserdownloadmanager-naimbh`, just like on Windows.

## 4. Continue with Claude Code

```bash
cd ~/Workstation/download-manager/my-download-manager
claude
```

Claude Code reads [../CLAUDE.md](../CLAUDE.md) automatically. That file holds every decision so far: Rust, design A, installers and portable builds, fast builds, the video/MP3 feature, and "no code yet". The 10 project subagents in `.claude/agents/` come with the repo.

A good first message on the Mac:

> Read CLAUDE.md and docs/plan/ROADMAP.md, then summarise where we are.

## 5. Keeping both machines in sync

```bash
git pull        # before you start working on a machine
git push        # when you stop
```

Commit and push before switching machines. The reference repos never change, so you don't need to pull them. To move them to their newest commits, run `bash scripts/clone-references.sh --latest`.
