class Corten < Formula
  desc "Rust-based file tagging system with FUSE virtual filesystem"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.15/corten"
  version "0.0.15"
  sha256 "c5bd40f524fef464521b352764de5fa02ffa254f956e224b8c042ccb4796cba7"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.15"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "e58ab28b96c89d619a53d5183bbaf91c06a5009734e26ee74eb6b02bb0a8a721"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "cfd5c19cce8e96f825db9074bd669de0125cb51e28659745aadd06d7862ebbfc"
  end

  def install
    # Build with fuse feature - FUSE libraries must be available
    system "cargo", "build", "--release", "--features", "fuse"
    bin.install "target/release/corten"
  end

  def group_exists?(group)
    require "shellwords"
    system("/usr/bin/getent", "group", Shellwords.escape(group), out: "/dev/null")
  end

  def post_install
    # Create fuse group if it doesn't exist (needed for FUSE mounting)
    system "/usr/sbin/groupadd", "-r", "fuse" unless group_exists?("fuse")

    # Add user to fuse group for mounting permissions
    system "/usr/sbin/usermod", "-aG", "fuse", ENV["USER"]

    # Ensure user_allow_other is enabled in fuse.conf
    fuse_conf = "/etc/fuse.conf"
    if File.exist?(fuse_conf)
      content = File.read(fuse_conf)
      unless content.include?("user_allow_other")
        File.write(fuse_conf, content.gsub(/^#?\s*user_allow_other.*$/, "user_allow_other"))
      end
    end
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end