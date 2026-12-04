# Homebrew cask for the Wrat app: a template.
#
# Lives in a tap (a repository named homebrew-wrat, e.g. egesecgin/homebrew-wrat,
# as Casks/wrat-app.rb). For each release, set `version` and `sha256` to the
# Wrat.dmg line of the release's SHA256SUMS; RELEASING.md has the commands.
# Then: brew install --cask egesecgin/wrat/wrat-app
#
# Only for a Developer ID signed and notarized release: Homebrew refuses to
# vouch for an app Gatekeeper would block.
cask "wrat-app" do
  version "0.2.0"
  sha256 "REPLACE_WITH_SHA256_OF_Wrat.dmg"

  url "https://github.com/egesecgin/wrat-app/releases/download/v#{version}/Wrat.dmg"
  name "Wrat"
  desc "Menu-bar dictation with a floating capsule"
  homepage "https://github.com/egesecgin/wrat-app"

  # Remove auto_updates once signed with a Developer ID and notarized.
  depends_on macos: :monterey

  app "Wrat.app"

  postflight do
    system_command "/usr/bin/xattr",
                   args: ["-dr", "com.apple.quarantine", "#{appdir}/Wrat.app"],
                   must_succeed: false
  end

  zap trash: [
    "~/Library/Application Support/wrat",
    "~/Library/Caches/wrat",
    "~/Library/LaunchAgents/dev.wrat.desk.login.plist",
  ]
end
