import Foundation

/// The invented messages that the demo shows.
enum SampleDocuments {
    static let gaugeQuestion = "How do I set up the rain gauge that came with my weather station?"

    static let gaugeAnswer = """
        # Setting up the rain gauge

        The gauge measures rain in **millimeters** and sends a reading every *five minutes*. \
        Mount it before you pair it, so the first readings are level.

        ## What you need

        - The gauge and its mounting bracket
        - Two M4 screws
        - A spirit level
        - [ ] Charge the station's battery
        - [x] Download the station app

        ## Steps

        1. Fix the bracket to a post at least 1 m above the ground.
        2. Check that the funnel is level, then tighten the screws.
        3. Hold the pairing button for three seconds until the light blinks.

        > Keep the gauge away from trees and roofs. Water that drips from them adds to the reading.

        The station reports each reading as JSON, which you can read with `curl`:

        ```sh
        curl https://example.com/api/stations/42/rain
        ```

        A reply looks like this:

        ```json
        {
          "station": 42,
          "rain_mm": 3.4,
          "period_minutes": 5
        }
        ```

        ---

        See the [mounting guide](https://example.com/guides/rain-gauge) for photos of each step.
        """

    static let hikeQuestion = "Can you plan a day hike for this weekend?"

    static let hikeAnswer = """
        ## A day on the ridge trail

        The ridge trail is a 14 km loop with about 600 m of climbing. Most people walk it in \
        **five to six hours**, with a long break at the lake.

        ### Before you leave

        - Check the forecast the evening before. Wind on the ridge is stronger than in the valley.
        - Pack 2 liters of water each. There is no tap after the car park.
        - Tell someone where you are going and when you expect to be back.

        ### The route

        1. Start at the north car park and follow the yellow markers through the forest.
        2. After 4 km, take the left fork up to the ridge.
        3. Walk along the ridge to the lake, then follow the river back down.

        > The last kilometer before the lake is steep and loose. Walking poles help on the way down.

        ### What to pack

        - [ ] A warm layer and a rain jacket, even on a sunny morning
        - [ ] Lunch and two snacks each, because the lake hut sells only drinks
        - [ ] A paper map of the park, since the phone signal drops on the ridge
        - [ ] Sun cream, a hat and sunglasses for the open stretch after the fork
        - [ ] A small first aid kit with plasters for blisters
        - [ ] A bag for your rubbish, as there are no bins after the car park

        ### Timing

        - Car park to the fork, 4 km, about 1 h 10 min
        - Fork to the ridge, 2 km, about 50 min
        - Ridge to the lake, 3.5 km, about 1 h 20 min
        - Lake back to the car park, 4.5 km, about 1 h 45 min

        Plan a break of 45 minutes at the lake. If you reach the fork after 11:00, take the \
        shorter forest loop instead, so you are off the ridge before the afternoon wind.

        ### If the weather turns

        1. Leave the ridge at the next marked path down. Each one reaches the river trail.
        2. Follow the river trail back to the car park. It stays in the trees the whole way.
        3. If you cannot go on, call the park office on the number printed on every marker.

        The river trail adds about 2 km, but it is sheltered and well marked. In fog, keep the \
        markers in sight and do not cut across the open slope.

        ### Afterwards

        The café at the north car park stays open until 18:00 at weekends. Its terrace looks \
        back at the ridge, so you can see the whole loop you walked.

        If you want to log your pace, this script turns the times you note at each marker into \
        minutes per kilometer:

        ```python
        markers = [(0.0, "09:00"), (4.0, "10:10"), (9.5, "12:20"), (14.0, "14:05")]

        def minutes(clock):
            hours, minutes = clock.split(":")
            return int(hours) * 60 + int(minutes)

        for (start_km, start), (end_km, end) in zip(markers, markers[1:]):
            pace = (minutes(end) - minutes(start)) / (end_km - start_km)
            print(f"{start_km:>4} to {end_km:>4} km: {pace:.1f} min/km")
        ```

        The trail map and opening times of the lake hut are on \
        [the park's page](https://example.com/parks/ridge-trail). Have a good walk!
        """

    static let manualQuestion = "Paste the whole maintenance manual for the station, please."

    static let longManual: String = {
        let topics = [
            "Cleaning the funnel", "Replacing the battery", "Checking the wind vane",
            "Calibrating the thermometer", "Updating the firmware", "Storing the station",
        ]
        var text = "# Station maintenance manual\n\n"
        for chapter in 1...60 {
            let topic = topics[(chapter - 1) % topics.count]
            text += "## \(chapter). \(topic)\n\n"
            text += """
                Do this every \(chapter % 4 + 1) months, or sooner after a storm. Turn the station \
                off first, and wait until the display is dark. Work on a dry day, because damp \
                parts collect dust that later blocks the sensors.

                - Remove the cover with the key that came in the box.
                - Wipe each part with a soft, dry cloth, and never use solvents.
                - Put the cover back and turn the station on again.

                If a reading still looks wrong after this, write down the time, the reading and \
                the weather, and compare it with the next day's readings before you change \
                anything else.


                """
        }
        return text
    }()

    static let summaryQuestion = "Thanks. What is the one thing I should not forget?"

    static let summaryAnswer = """
        Turn the station **off** before you open it. Everything else in the manual can wait for \
        a dry day.
        """

    static let codeQuestion = "Can I read the rain total from the station in an app?"

    static let codeAnswer = """
        Yes. The station serves its readings as JSON, so a few lines of Swift are enough:

        ```swift
        import Foundation

        struct RainReading: Decodable {
            let station: Int
            let rainMillimeters: Double
        }

        // Reads the rain of the last five minutes.
        func latestRain(station: Int) async throws -> Double {
            let url = URL(string: "https://example.com/api/stations/\\(station)/rain")!
            let (data, _) = try await URLSession.shared.data(from: url)
            let decoder = JSONDecoder()
            decoder.keyDecodingStrategy = .convertFromSnakeCase
            let reading = try decoder.decode(RainReading.self, from: data)
            return reading.rainMillimeters
        }
        ```

        To add up a whole day, save the readings and let Python do the rest:

        1. Save a reading every five minutes:

           ```sh
           curl https://example.com/api/stations/42/rain >> readings.jsonl
           ```
        2. Add up what the file holds:

           ```python
           import json

           # Each line of the file holds one reading.
           def daily_total(path):
               total = 0.0
               with open(path) as readings:
                   for line in readings:
                       total += json.loads(line)["rain_mm"]
               return round(total, 1)

           print(daily_total("readings.jsonl"))
           ```

        A day with more than 20 mm counts as heavy rain.
        """

    static let weekQuestion = "How much did it rain this week?"

    static let weekAnswer = """
        About 49 mm in total. Here is each day from the station's log:

        ```rain
        Mon 4.2
        Tue 0
        Wed 12.5
        Thu 21.3
        Fri 3.1
        Sat 0
        Sun 7.8
        ```

        Thursday counts as heavy rain. To export the log yourself, run this on the station:

        ```console
        $ station export --days 7
        Reading 2016 samples
        Writing rain.csv
        Done in 1.4 s
        ```

        The file has one row for every five minutes.
        """

    static let gaugeChoiceQuestion = "Which rain gauge should I buy?"

    static let gaugeChoiceAnswer = """
        A tipping bucket suits most gardens. The two common kinds differ in **upkeep**:

        | Gauge | What to know before you buy it |
        | --- | --- |
        | Tipping bucket | Counts each tip of a small bucket, so it needs a level base and a clean \
        funnel. See the [setup guide](https://example.com/setup). |
        | Optical | Has no moving parts and hardly needs care.<br>It costs *twice* as much and \
        reads ~~snow~~ hail as rain. |

        Here is how close each one came to a manual gauge last week:

        | Day | Bucket | Optical |
        | :-- | --: | :-: |
        | Monday | 4.2 mm | 4.4 mm |
        | Wednesday | 12.5 mm | 11.9 mm |
        | Thursday | 21.3 mm | 23.0 mm |

        This is what the shops near you ask for them:

        | Shop | Bucket | Optical | Spare funnel | Delivery | In stock |
        | :-- | --: | --: | --: | :-- | :-: |
        | Acme Garden | 40 € | 85 € | 6 € | 3 to 5 days | yes |
        | Weather & Co. | 44 € | 79 € | | Tomorrow, if you order before noon | no |

        Set `tip_volume` to 0.2 for the bucket, and compare it with a manual gauge once a month.
        """

    static let pendulumQuestion = "How long is a pendulum that swings once a second?"

    static let pendulumAnswer = #"""
        About **25 cm**. The time of one swing follows from the length $L$:

        $$T = 2\pi \sqrt{\frac{L}{g}}$$

        | Length | One swing | Swings per minute |
        | --- | --- | --- |
        | 0.25 m | 1.00 s | 60 |
        | 1.00 m | 2.01 s | 30 |

        This function gives the length for a time:

        ```swift
        func length(_ t: Double) -> Double {
            9.81 * pow(t / (2 * .pi), 2)
        }
        ```
        """#

    static let readingsQuestion = "How many readings do I need before I can trust the gauge?"

    static let readingsAnswer = #"""
        ## How many readings are enough

        Each reading $x_i$ misses the true rain $\mu$ by a little. The average of $n$ readings is

        $$
        \bar{x} = \frac{1}{n} \sum_{i=1}^{n} x_i
        $$

        and its error shrinks with $\sqrt{n}$, so four times as many readings halve it.

        ### Working it out

        1. Find the spread $\sigma$ of the readings:

           \[
           \sigma = \sqrt{\frac{1}{n - 1} \sum_{i=1}^{n} (x_i - \bar{x})^2}
           \]

        2. Divide it by \(\sqrt{n}\) to get the error of the average.
        3. Choose $n$ so that twice that error stays below the error $e$ that you accept.

        > With $\sigma = 0.4$ mm and $e = 0.1$ mm, that takes
        >
        > $$n \ge \left(\frac{2\sigma}{e}\right)^2 = 64$$
        >
        > readings, a little over five hours at one reading every five minutes.

        The true rain then lies within twice the error of the average about 95% of the time:

        ```math
        P\left(\bar{x} - \frac{2\sigma}{\sqrt{n}} \le \mu \le \bar{x} + \frac{2\sigma}{\sqrt{n}}\right)
        = \frac{1}{\sqrt{2\pi}} \int_{-2}^{2} e^{-t^2/2}\,dt \approx 0.954
        ```

        ### Getting there sooner

        A second gauge costs $45 and its bracket $12. Two gauges side by side divide the error by \#
        $\sqrt{2}$ in the same time. The station keeps its readings in $HOME/rain, or in \#
        $RAIN_DIR/readings if you set it.
        """#

    static let trailQuestion = "What will I see on the way to the lake?"

    static let trailAnswer = """
        The path starts in a **pine forest** ![pine tree](demo:tree.fill?1x1) and climbs for an \
        hour. Look for the yellow signs ![arrow sign](demo:signpost.right.fill?1x1) at each fork.

        ![The ridge above the forest](demo:mountain.2.fill?300x200)

        You pass two places worth a stop:

        - The old bridge, where the water is loudest in spring:

          ![A stone bridge over a stream](demo:water.waves?400x200)

        - A hut that sells tea ![cup of tea](demo:cup.and.saucer.fill?1x1) on weekends.

        The hut keeps a map of the valley, which opens from its picture:

        [![Map of the valley](demo:map.fill?300x150)](https://example.com/map)

        Behind the last bend, the lake lies between two firs:

        ![The lake between two firs](demo:tree.fill?later=180x260)

        This one was taken last winter:

        ![The lake under ice](lake.jpg)

        | Stop | Walking time |
        | --- | --- |
        | Bridge ![bridge](demo:water.waves?1x1) | 40 min |
        | Hut | 1 h 10 min |

        ## The paths

        | Path | State | Signs | Water | Hut |
        | --- | --- | --- | --- | --- |
        | Ridge | ![open](demo:badge?open) | ![2 signs missing](demo:badge?2%20signs%20missing) | \
        ![3 springs](demo:badge?3%20springs) | ![open on weekends](demo:badge?open%20on%20weekends) |
        | Stream | ![closed](demo:badge?closed) | ![new signs](demo:badge?new%20signs) | \
        ![1 spring](demo:badge?1%20spring) | \
        [![closed until May](demo:badge?closed%20until%20May)](https://example.com/hut) |
        | Lake ![ice](demo:snowflake?1x1) | ![open](demo:badge?open) | \
        ![all signs](demo:badge?all%20signs) | none | none |

        | In the morning | In the evening |
        | --- | --- |
        | ![The summit at sunrise](demo:sunrise.fill?later=1080x2340) | \
        ![The summit at sunset](demo:sunset.fill?later=1080x2340) |
        | The view at six | The view at nine |

        Take a jacket ![jacket](demo:wind?1x1) even in July.
        """

    static let arabicQuestion = "ما الذي أحتاجه لنزهة في نهاية الأسبوع؟"

    static let arabicAnswer = """
        ## قائمة النزهة

        هذه قائمة بسيطة لنزهة **قصيرة** في نهاية الأسبوع:

        - خبز طازج وجبن
          - جبن أبيض
          - جبن أصفر
            - شرائح رقيقة
        - تفاح أحمر
        - ماء بارد لكل شخص

        1. اختر مكانًا قريبًا من الظل.
        2. احمل كيسًا للنفايات.

        > لا تنسَ أن تتحقق من حالة الطقس قبل الخروج.
        >
        > - قبعة للشمس
        > - معطف خفيف
        >   1. للمساء

        يبقى الرمز من اليسار إلى اليمين، مثل `let total = 3`:

        ```swift
        let items = ["bread", "apples", "water"]
        print(items.count)
        ```

        | الغرض | العدد | ملاحظات |
        | --- | --: | --- |
        | ماء | 4 | زجاجة لكل شخص، وزجاجة إضافية في الأيام الحارة |
        | خبز | 2 | طازج من الصباح |

        اقرأ المزيد على [الموقع](https://example.com).
        """
}
