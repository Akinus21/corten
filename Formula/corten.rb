class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.2/corten"
  version "0.0.2"
  sha256 "59527cf4e21ec02ddacf2c0a6249309a1a70389b6e4e77c0155e4b19d8fbf95f"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.2"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "1fa341705417775becd6ca375670b0ef9a997d9976af8534594f57af09d71b38"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "1889c4b9b6649bb11a0d7f72a271fa094fa5abfdf6ad97ff7d612a2b52a3a048"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
