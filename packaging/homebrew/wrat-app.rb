# Homebrew cask for the Wrat app: a template.
#
# Lives in the tap egesecgin/homebrew-wrat as Casks/wrat-app.rb. For each
# release, set `version` and `sha256` to the Wrat.dmg line of the release's
# SHA256SUMS; RELEASING.md has the commands.
# Then: brew install --cask egesecgin/wrat/wrat-app
cask "wrat-app" do
  version "0.5.0"
  sha256 "REPLACE_WITH_SHA256_OF_Wrat.dmg"

  url "https://github.com/egesecgin/wrat-app/releases/download/v#{version}/Wrat.dmg"
  name "Wrat"
  desc "Menu-bar dictation with a floating capsule"
  homepage "https://github.com/egesecgin/wrat-app"

  depends_on macos: :monterey

  app "Wrat.app"

  # For an ad hoc signed release, which macOS would not open otherwise. With a
  # Developer ID, take this out and put `auto_updates true` above.
  postflight do
    system_command "/usr/bin/xattr",
                   args: ["-dr", "com.apple.quarantine", "#{appdir}/Wrat.app"],
                   must_succeed: false
  end

  # Before an upgrade too: a Wrat that goes on running has lost its files.
  # (Not before the one from 0.4.0, whose cask did not have this line.)
  uninstall quit: "dev.wrat.desk"

  zap trash: [
    "~/Library/Application Support/wrat",
    "~/Library/Caches/wrat",
    "~/Library/LaunchAgents/dev.wrat.desk.login.plist",
  ]

  caveats <<~TEXT
    After an update, open Wrat again; if it was still running, quit it first.
    macOS then asks for the microphone and Accessibility again. In Wrat, press
    Allow for each. The old entry in System Settings can look switched on and
    do nothing.
  TEXT
end
