# Glass Widgets Theme

<div dir="rtl">

شكل جديد لسطح المكتب على Windows 11: شريط زجاجي بدل شريط المهام، جزيرة بأعلى الشاشة، وبطاقات على سطح المكتب (ساعة، طقس، موسيقى، مهام، تقويم، ملاحظات).

## التنصيب

1. اكبس الزر الأخضر **Code** فوق، وبعدين **Download ZIP**.
2. كليك يمين على الملف، واختار **Extract All**. لا تشغّله من جوّا الـ ZIP.
3. افتح المجلد وشغّل واحد منهن:
   - جهاز ضعيف: `Install-Light.cmd`
   - جهاز قوي: `Install.cmd`

ما بدو صلاحيات Administrator، وما بينزّل شي من الإنترنت.

**رسالة Windows:** البرنامج مو موقّع (ما إله شهادة مدفوعة)، فممكن Windows يحذّرك أول مرة. الكود كامل بمجلد `source` إذا بدك تشوفه.

**إذا فشل التنصيب:** المنصّب بيرجّع كل شي متل ما كان، وبيكتب السبب بالنافذة. لا تطفّي Defender ولا تعمل استثناء. ابعت صورة النافذة، وصورة من **Windows Security > Protection history**.

## الإلغاء

شغّل `Uninstall.cmd`. بيرجع شريط Windows وخلفيتك وإعداداتك القديمة. إذا كانت خلفيتك عرض صور متغيّر (Slideshow)، بترجع الصورة اللي كانت ظاهرة، والعرض بتشغّله من الإعدادات. إذا حذفت المجلد اللي نزّلته، في نسخة منه هون:

`%LOCALAPPDATA%\Programs\Glass-Widgets\Uninstall.cmd`

## أول شي بعد التنصيب

- **الطقس:** ما فيه مدينة. اكبس على بطاقة الطقس وحط مدينتك.
- **سكّرت الويدجز؟** بتطلع أيقونة **Widgets** على سطح المكتب، اكبسها مرتين.
- **الإعدادات:** كليك يمين على مكان فاضي بالشريط.

## شو الفرق بين النسختين

| | `Install.cmd` | `Install-Light.cmd` |
|---|---|---|
| الزجاج | حي، بيتحرك مع اللي وراه | صورة مغبّشة من الخلفية |
| زجاج ورا نوافذ البرامج | إي | لأ |
| الظل وتكبير الأيقونات | إي | لأ |
| الثواني بالساعة | إي | لأ |
| عدّاد Claude وCodex | إي | لأ |

البطاقات والشريط والجزيرة نفسهن بالنسختين.

## قديش بياخد من الجهاز

انقاس على جهاز قوي (Ryzen 7 7800X3D، RTX 5080، شاشتين، وحدة منهن 4K)، على النسخة الكاملة، وما حدا عم يستعمل الويدجز:

| | |
|---|---|
| الرام | حوالي 80 MB |
| المعالج | 1.4 إلى 2.6 % من نواة وحدة، يعني أقل من 0.2 % من المعالج كله |
| كرت الشاشة، البرنامج نفسه | حوالي 0.05 % |

الزجاج بيرسمه Windows نفسه، وحصته مو محسوبة بهالأرقام. هاد أكتر شي ممكن ينحس على كرت ضعيف، وكرمال هيك في نسخة خفيفة. **النسختين ما انجرّبوا على جهاز ضعيف.**

## قبل ما تلعب

الشريط بيختفي لحاله وقت تفتح لعبة شاشة كاملة. ما انجرّب مع ألعاب فيها حماية من الغش متل VALORANT. الأضمن تسكّره قبلها: كليك يمين على الشريط، وبعدين **Close all widgets**.

</div>

## English

A glass desktop for Windows 11 (64-bit). Download the ZIP, extract it, run `Install-Light.cmd` (weak PC) or `Install.cmd`. `Uninstall.cmd` takes everything back. The program is not signed, so Windows may warn about it. It installs itself for the current user without administrator rights or scripts, and takes everything back if a step fails. Do not turn off Windows Security for it.

## Credits and licence

`files/utility-widgets.exe` is a changed version of **[Smooth](https://github.com/fursonek/smooth)** by fursonek and the Smooth contributors, by way of **Windows All-in-One Utility**. It is licensed under the [GPL-3.0](LICENSE). The full source of this version is in [`source`](source), the earlier changes are in [`source/CHANGES.txt`](source/CHANGES.txt), the later ones in [`source/CHANGES-THEME.txt`](source/CHANGES-THEME.txt), and other sources are in [`source/THIRD_PARTY_NOTICES.md`](source/THIRD_PARTY_NOTICES.md). This is not an official Smooth release.
