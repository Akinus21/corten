class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.45/corten"
  version "0.0.45"
  sha256 "950ffedccea54c7e8b15cce8b09014f72581fbdb884ed1e328f76f88073714b7"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.45"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "04a9505b23fa2758adb0bb95adee86d9bf2a6c2aca1cf18db43f9d50b02c846f"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "62d6f9820466c7ca07349ba7fd3b88023b862326966a5d312abcc6f832833038"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
