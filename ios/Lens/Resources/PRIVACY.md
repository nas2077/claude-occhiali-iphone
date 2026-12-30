# Privacy

This is the privacy statement for Lens, the iPhone app for RayNeo iO glasses with the io-local firmware. I am one person and I am not connected to RayNeo. Last changed: 29 December 2026.

**I collect nothing through Lens.** Lens has no account, no analytics, no ads and no tracking. I run no server for it. I cannot see your data.

## Listening

Lens listens through the microphone of the glasses. It never uses the microphone of the iPhone. It does not listen before you agree to it on a page that says what it does. After that it goes on, also with the phone locked, until you press "Pause for 30 minutes" or turn "Listen all day" off. Both are in the Record tab. You can read the page again in Settings, under "What listening does".

## Where your data goes

Lens works in one of two ways. You choose one when you first open it, and can change it in Settings.

- **With your own relay.** The relay is a program that you run on your own computer. You type its address in Lens. Until you do, Lens sends it nothing.
- **On this phone.** There is no relay. The iPhone does the work itself, and you can add an AI provider with your own key.

## With your own relay

Your data goes between your iPhone, your glasses and your relay.

- **Sound from the microphone of the glasses.** It goes to your iPhone and then to your relay. The relay turns it into text and does not keep the sound. If the relay cannot be reached, the glasses or the iPhone keep the sound until it can be sent.
- **Text of what was said, meetings, notes, questions and to-dos.** Your relay keeps them on your computer.
- **Voices that you name.** Your relay keeps a voiceprint on your computer, so that it can say who spoke.
- **Calendar entries, if you turn this on.** They go to your relay and your glasses.
- **Reminders, if you allow this.** They go to your relay and your glasses. Lens also adds reminders to Apple Reminders.
- **Your location, if you allow this.** It goes to Apple, for the weather, places, drive times and directions. During a route a point rounded to about 200 metres goes to OpenStreetMap's free servers, for the streets around you. The weather comes from Open-Meteo, which gets a point rounded to about a kilometre. Your relay also gets the name of your town with the weather. For the compass of the glasses, Lens works on the iPhone with where you are, and sends the glasses only angles.
- **The battery level of the iPhone.** It goes to your relay and your glasses.
- **The log of Lens and of the glasses.** It goes to your relay.
- **Lens's own settings, recent places and saved dashboards.** They stay on your iPhone.

### The AI provider of your relay

Your relay sends text to the AI provider that you chose when you set it up. That is Claude, from Anthropic, if you chose nothing else. It can also be OpenAI, Google, another service, or a model on your own computer. The text can be what was said near you, your questions, and calendar entries, reminders, notes, the weather and the name of your town when they are needed for an answer. The sound is not sent to them. If the provider searches the web for an answer, it does that itself. What the provider does with the text is in its own terms. You have your own account and key there. I am not part of it.

## On this phone

- **Sound from the microphone of the glasses.** Apple's speech recognition turns it into text on the iPhone. The sound does not leave the iPhone, and neither the sound nor the text is kept. The iPhone gets the files for each language from Apple.
- **Without an AI key.** Apple's model on the iPhone answers. Your questions and what is said go nowhere.
- **With your own AI key.** Lens sends text straight to the provider you chose: Anthropic, OpenAI, Google, or a server of your own. It sends what you ask after the wake phrase or type, with the name of your town and the weather. It also sends what you have translated, where Apple's translation does not cover it, and the list of names you typed in Settings when it helps. It does not send sound, your calendar or your reminders.
- **Cards that come up by themselves.** They are off until you turn them on. When they are on, the text of everything the glasses hear near you goes to that provider.
- **Your AI key.** It is in the iPhone's keychain and in no backup. Lens sends it only to its provider and does not write it to its log.
- **Calendar, reminders and location, if you allow them.** Calendar entries and reminders go to your glasses. Your location goes to Apple, for the weather, places, drive times and directions. Things you ask Lens to remember are added to Apple Reminders.
- **What it costs.** Lens keeps a count of requests and an estimate of their price on the iPhone.

What the provider does with the text is in its own terms. You have your own account there. I am not part of it.

If you had a relay before, sound that still waited for it stays on the iPhone until you use the relay again or delete Lens.

## The firmware and the mirror

- **Getting io-local without a relay.** Lens gets the io-local files from GitHub. GitHub sees your internet address. Lens checks that I signed the files.
- **The first install.** It needs RayNeo's own update file. If you agree on the page that asks, Lens gets that one file from RayNeo's server, and their server sees your internet address once. You can choose the file yourself instead, and then Lens does not go there.
- **The mirror.** It is off until you start it, and it stops by itself. While it is on, the glasses send a copy of their picture to your iPhone. That picture can show your calendar, messages and notifications. With a relay, it also goes to the relay's page on your computer while that page is open. The relay does not keep it. A recording is made only when you press Record, and it stays in your browser or on your iPhone.

## Other people

The glasses can hear people around you. You decide when Lens listens. You must tell people, or ask them, where the law says so.

## Apps that you add

You can add small apps of your own for the glasses. An app gets your calendar entries, or reaches an address on the internet or a device on your home network, only if you allow it for that app in Lens. What it sends there is up to whoever wrote it.

An app can ask you to fill in a form in Lens, and it can save data of its own. Both stay on your iPhone. Passwords and access tokens from the form are in the iPhone's keychain, are in no backup, and are not written to the log of Lens. The app gets what you fill in and can send it to the addresses you allowed. If you remove the app, all this is deleted.

## TestFlight

Lens comes to you through Apple's TestFlight. Apple gives me crash reports, basic numbers such as how often a build was opened, the kind of device, and the feedback you send. If I invited you by email, I also see your name and email address. I use this only to fix Lens. Apple's own privacy policy covers TestFlight.

## Links from other apps

If you share a short map link to Lens, Lens opens it once to find the place. The website of that link then sees a request from your iPhone.

## Deleting your data

- On the iPhone: delete Lens. This deletes what it kept. iOS can leave passwords and AI keys in the keychain. Remove your apps and your AI key in Lens first to delete them. If an AI key was left, Lens deletes it when you install it again and choose "On this phone". Reminders that it added stay in Apple Reminders.
- On your computer: delete meetings in Lens, or delete the relay's data folder. The README of the project says where it is.
- At the AI provider: use their website.
- On the glasses: Maintenance in Lens can erase the sound they hold.
- I have nothing to delete, except TestFlight feedback. Write to me and I delete what I can.

## Children

Lens is not made for children.

## Contact

Andrew Nelson. Write to me at https://github.com/nelssec/io-local/issues, or with "Send Beta Feedback" in TestFlight. An issue there is public, so do not put private things in it. If this statement changes, the new one is at https://github.com/nelssec/io-local/blob/main/PRIVACY.md with a new date.
