class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.16/corten"
  version "0.0.16"
  sha256 "60c3e7300ae212afabefe661c1b85b09f9e9ad11f2e8963393634cd9f3556b97"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.16"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "b8fb79fa33261742a7e676def5c5c24e37d191d9fbd175afce947ab5a0e42db1"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "9c5f85ac1c2b0d70dc01896f8e40a2512f266dc7e9c5f94c2ec49a6cdcbc0455"
  end

  depends_on "libfuse" => :linux

  def install
    # Build with fuse feature - FUSE libraries must be available
    system "cargo", "build", "--release", "--features", "fuse"
    bin.install "target/release/corten"

    # Create config directory and default config
    config_dir = etc/"corten"
    config_dir.mkpath
    config_file = config_dir/"config.toml"
    if !config_file.exist?
      config_file.write <<~TOML
        # Watched directories - corten monitors these for file changes
        watch_dirs = [
            "~/Documents",
            "~/Downloads"
        ]

        # AI Backend configuration
        [ai]
        # Ollama endpoint
        base_url = "http://localhost:11434"
        # Default model for auto-tagging suggestions
        model = "ollama/minimax-m2.7:cloud"
      TOML
    end
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
