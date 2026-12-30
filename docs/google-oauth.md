# Gmail access: Career Agent's Google client

Career Agent reads job emails with Google's read-only Gmail permission (`gmail.readonly`). Users press **Continue with Google**; Google's page opens in their default browser (Google doesn't allow its sign-in inside an app's embedded browser), they pick an account and allow access, and the browser hands the permission back to the app on a one-time `127.0.0.1` address protected by PKCE. The long-lived token is kept in the system keychain. Mail goes from Google straight to the user's computer: there is no Career Agent server.

The app uses **one** Google client that ships inside it. Users never create anything in Google Cloud. (Developers and organizations can still use their own client from Gmail → Advanced.)

## One-time setup (the publisher, about 15 minutes)

1. **Project.** In Google Cloud console, create a project named *Career Agent*.
2. **API.** APIs & Services → Library → *Gmail API* → Enable.
3. **Branding / consent screen.** Google Auth Platform → Branding: app name *Career Agent*, support email, logo, home page, privacy policy and terms links (the privacy policy must describe the Gmail use below).
4. **Audience.** User type *External*. Publishing status: press **Publish app** so it is **In production**. (In *Testing*, Google expires every user's permission after 7 days.)
5. **Data access.** Add the scope `https://www.googleapis.com/auth/gmail.readonly` only.
6. **Client.** Clients → Create client → type **Desktop app**, name *Career Agent desktop*. Copy the client ID and secret into `google-client.env` (see `google-client.env.example`). Never commit that file. Google treats a desktop client's secret as not confidential; PKCE and the loopback address are the protection.
7. Build with `run-app.command` (it loads `google-client.env`). Gmail → **Continue with Google** now works for any Google account.

Until Google verifies the app, users see *“Google hasn't verified this app”* (Advanced → Go to Career Agent) and at most 100 accounts can connect. That's fine for personal use and a beta.

## Before a public release: verification

`gmail.readonly` is a **restricted** scope, so Google reviews the app before lifting the 100-account limit and the warning screen:

- Verify the home-page domain in Search Console; host the privacy policy there.
- The privacy policy must state: what is read (job-related emails only, found by sender and subject), that it is processed on the user's device, never sent to Career Agent servers, never sold or used for ads, and how to revoke (Gmail → Turn off, or Google Account → Security → Third-party access).
- Submit for verification with a short demo video of the consent flow and the Gmail sheet, and a justification for `gmail.readonly` (reading application status emails; no narrower scope gives message content).
- Google's annual security assessment (CASA) is required for apps that store or transmit restricted data on servers. Career Agent has none; state that clearly in the submission. Budget for the assessment in case Google asks for it anyway.
- Once approved, set `CA_GOOGLE_VERIFIED=1` in `google-client.env` and rebuild.

## What the app guarantees in code

- Only `gmail.readonly` is requested. If a user unticks it on Google's page, the grant is revoked and they're asked to try again.
- Only job emails are opened (the search is in `gmail::search_query`).
- A permission Google stops honouring (removed by the user, password change) shows **Reconnect** instead of failing silently.
- Turning Gmail off revokes the permission at Google, not only on the computer.
- Sign-in can be cancelled; only one runs at a time.
