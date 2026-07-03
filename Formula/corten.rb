class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.44/corten"
  version "0.0.44"
  sha256 "5a1ace42d182c9937327897c2a420e3871ea6b7a6aabfd221d539015d5740252"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.44"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "30175cf3ce427f917f96d51196c5c87ec1ad288933c126547d36fafbdd8d24d5"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "c09bad1e4f8e30b54133b4e98d1b4ad0e25df577e3e1279c2e2ddf18d563193c"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
