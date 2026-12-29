# Turning on the signing of releases

This is about the download from GitHub. The package for the Microsoft Store needs no certificate of ours: the Store signs it. See [store.md](store.md).

For the maintainer. The release workflow can already sign, but it does so only when the repository variable `SIGNPATH_ORGANIZATION` exists. Without it, releases stay unsigned.

## Once, after SignPath Foundation accepts the project

1. **Turn on multi-factor authentication** for GitHub and SignPath. Also require it for the organization on GitHub: **Settings**, **Authentication security**.
2. **Set up the project in SignPath.** Give it the slug `spyglass-capture` and the URL of this repository. Add the trusted build system **GitHub.com** to the organization and link it to the project.
3. **Add two artifact configurations** and paste these files: [`programs`](../installer/signpath/programs.xml) and [`installer`](../installer/signpath/installer.xml). The names are the slugs.
4. **Check the signing policies.** The workflow uses `release-signing` for a tag. That policy needs approval by hand and origin verification. If it limits the branch names, a release from a tag such as `v0.5.0-alpha` must be allowed. When the approver also submits, turn on self-approval.
5. **Make an API token** for a user in SignPath who may submit requests. Then run these commands. The second one asks for the token, so it does not end up in the history of your terminal.

   ```powershell
   gh variable set SIGNPATH_ORGANIZATION --repo Nautic-Administration-Tools/spyglass-capture --body "<organization id>"
   gh secret set SIGNPATH_API_TOKEN --repo Nautic-Administration-Tools/spyglass-capture
   ```

6. **Try it without publishing:**

   ```powershell
   gh workflow run release.yml --repo Nautic-Administration-Tools/spyglass-capture -f policy=test-signing
   ```

7. **Update the texts** that say the programs are not signed: `README.md`, `.github/release.md` and [the code signing policy](code-signing.md).

## Every release

Push the version tag as usual. After the tests, SignPath asks for approval twice: first for the programs, then for the installer that contains them. Each request waits two hours. Compare the commit in the request with the tag before you approve. The workflow publishes only when every file has a signature that Windows trusts.

If a request runs out of time, run the failed job again on GitHub. SignPath allows three of these per build.

## Not tried yet

Nothing has been signed so far, because that needs the account. Look at one thing in the first trial: Inno Setup fills the product name and version of the installer with spaces at the end. If SignPath refuses the installer for that reason, ask them how to write the restriction.
