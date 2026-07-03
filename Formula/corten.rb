class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.42/corten"
  version "0.0.42"
  sha256 "fbe7603adbfdd4b34c10ca303c441dbccf574decc6d35a16516926ec434cd3dd"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.42"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "32ee648c3a7b77793025d323fc4fdbeb1f7c9c3cb126a76eac44b83c6fd1999b"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "5c962762294c48cd140c296613edeacb9f2d47b0cbb63c9879992ef79bbbfabb"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
