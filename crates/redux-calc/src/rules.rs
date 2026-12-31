use redux_core::Game;
use redux_mods::{ModFlags, ModType};

#[derive(Clone, Copy, Debug)]
pub struct GameRules {
    pub game: Game,
    pub life_per_level: f64,
    pub life_base: f64,
    pub mana_per_level: f64,
    pub mana_base: f64,
    pub spirit_base: f64,
    pub base_evasion: f64,
    pub acc_per_level: f64,
    pub life_per_str: f64,
    pub melee_phys_inc_per_str: f64,
    pub acc_per_dex: f64,
    pub evasion_inc_per_dex: f64,
    pub mana_per_int: f64,
    pub es_inc_per_int: f64,
    pub base_crit_multiplier_pct: f64,
    pub crit_ailment_dot_multi: f64,
    pub armour_hit_factor: f64,
    pub default_resist_cap: f64,
    pub hard_resist_cap: f64,
    pub default_resist_penalty: f64,
    pub default_chaos_resist_penalty: f64,
    pub default_suppression_effect: f64,
    pub default_deflect_effect: f64,
    pub deflect_chance_cap: f64,
}

const HOLLOW_PALM_DAMAGE: [(f64, f64); 40] = [
    (11.0, 17.0), (18.0, 27.0), (27.0, 41.0), (37.0, 55.0), (47.0, 70.0),
    (57.0, 86.0), (67.0, 100.0), (78.0, 117.0), (88.0, 132.0), (99.0, 148.0),
    (109.0, 164.0), (114.0, 171.0), (118.0, 177.0), (128.0, 192.0), (138.0, 207.0),
    (146.0, 219.0), (155.0, 233.0), (164.0, 245.0), (172.0, 258.0), (180.0, 270.0),
    (187.0, 281.0), (194.0, 291.0), (200.0, 300.0), (207.0, 310.0), (213.0, 320.0),
    (219.0, 329.0), (226.0, 339.0), (232.0, 348.0), (239.0, 358.0), (245.0, 367.0),
    (251.0, 377.0), (258.0, 387.0), (264.0, 396.0), (270.0, 405.0), (276.0, 415.0),
    (283.0, 424.0), (289.0, 434.0), (295.0, 443.0), (302.0, 452.0), (308.0, 462.0),
];

const POE2_LEECH_RESISTANCE: [f64; 100] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    248.0, 638.0, 987.0, 1416.0, 1835.0, 2246.0, 2634.0, 3013.0, 3384.0, 3742.0,
    4077.0, 4405.0, 4717.0, 5022.0, 5307.0, 5453.0, 5601.0, 5749.0, 5892.0, 6038.0,
    6178.0, 6314.0, 6453.0, 6586.0, 6718.0, 6848.0, 6973.0, 7097.0, 7218.0, 7336.0,
    7453.0, 7565.0, 7674.0, 7781.0, 7884.0, 8003.0, 8119.0, 8227.0, 8332.0, 8432.0,
    8528.0, 8619.0, 8706.0, 8789.0, 8867.0, 8942.0, 9013.0, 9080.0, 9144.0, 9204.0,
    9262.0, 9316.0, 9367.0, 9415.0, 9460.0, 9502.0, 9542.0, 9579.0, 9613.0, 9645.0,
    9675.0, 9703.0, 9729.0, 9752.0, 9775.0, 9795.0, 9814.0, 9831.0, 9847.0, 9861.0,
];

const POE1_AILMENT_THRESHOLD: [f64; 100] = [
    22.0, 26.0, 31.0, 36.0, 42.0, 48.0, 55.0, 62.0, 70.0, 78.0,
    87.0, 97.0, 107.0, 119.0, 131.0, 144.0, 158.0, 173.0, 190.0, 207.0,
    226.0, 246.0, 267.0, 290.0, 315.0, 341.0, 370.0, 400.0, 432.0, 467.0,
    504.0, 543.0, 585.0, 630.0, 678.0, 730.0, 785.0, 843.0, 905.0, 972.0,
    1042.0, 1118.0, 1198.0, 1284.0, 1375.0, 1472.0, 1575.0, 1685.0, 1802.0, 1927.0,
    2059.0, 2200.0, 2350.0, 2509.0, 2678.0, 2858.0, 3050.0, 3253.0, 3469.0, 3698.0,
    3942.0, 4201.0, 4476.0, 4768.0, 5078.0, 5407.0, 5756.0, 6127.0, 6520.0, 6937.0,
    7380.0, 7850.0, 8348.0, 8876.0, 9436.0, 10030.0, 10660.0, 11328.0, 12036.0, 12787.0,
    13582.0, 14425.0, 15319.0, 16265.0, 17268.0, 18331.0, 19457.0, 20649.0, 21913.0, 23250.0,
    24667.0, 26168.0, 27756.0, 29438.0, 31220.0, 33105.0, 35101.0, 37214.0, 39450.0, 41817.0,
];

/// From monster level 66 on: what multiplies the life of an enemy, then of a boss, and the ailment threshold of a boss.
const POE1_MAP_THRESHOLD: [[f64; 3]; 20] = [
    [1.01, 2.8, 0.65],
    [1.03, 2.8, 0.64],
    [1.05, 2.8, 0.63],
    [1.09, 3.03, 0.59],
    [1.13, 3.16, 0.58],
    [1.19, 3.32, 0.57],
    [1.24, 3.48, 0.56],
    [1.3, 5.63, 0.55],
    [1.36, 5.97, 0.53],
    [1.43, 6.32, 0.52],
    [1.49, 6.66, 0.51],
    [1.55, 6.99, 0.5],
    [1.61, 10.46, 0.49],
    [1.68, 11.32, 0.48],
    [1.77, 13.01, 0.48],
    [1.87, 15.43, 0.47],
    [1.98, 17.2, 0.47],
    [2.09, 19.64, 0.47],
    [2.17, 21.46, 0.47],
    [2.25, 21.46, 0.47],
];

const POE2_POISE_THRESHOLD: [f64; 100] = [
    30.0, 40.0, 48.0, 57.0, 67.0, 79.0, 93.0, 106.0, 122.0, 142.0,
    165.0, 192.0, 220.0, 254.0, 290.0, 344.0, 390.0, 437.0, 488.0, 542.0,
    599.0, 659.0, 724.0, 791.0, 862.0, 937.0, 1015.0, 1097.0, 1183.0, 1273.0,
    1367.0, 1464.0, 1567.0, 1660.0, 1758.0, 1864.0, 1976.0, 2093.0, 2219.0, 2352.0,
    2494.0, 2644.0, 2804.0, 2971.0, 3150.0, 3369.0, 3598.0, 3846.0, 4109.0, 4387.0,
    4685.0, 5002.0, 5338.0, 5697.0, 6078.0, 6485.0, 6915.0, 7377.0, 7866.0, 8386.0,
    8940.0, 9528.0, 10153.0, 10819.0, 26703.0, 28651.0, 30662.0, 32890.0, 35192.0, 53405.0,
    57263.0, 61392.0, 65810.0, 70537.0, 106973.0, 114630.0, 122820.0, 131580.0, 140949.0, 213635.0,
    225270.0, 236905.0, 248540.0, 260175.0, 271810.0, 283445.0, 295080.0, 306715.0, 318350.0, 329985.0,
    341620.0, 353255.0, 364890.0, 376525.0, 388160.0, 399795.0, 411430.0, 423065.0, 434700.0, 446335.0,
];

const POE2_AILMENT_THRESHOLD: [f64; 100] = [
    15.0, 20.0, 24.0, 28.0, 34.0, 39.0, 46.0, 52.0, 60.0, 70.0, 81.0, 95.0, 110.0, 126.0, 144.0,
    171.0, 193.0, 218.0, 245.0, 275.0, 306.0, 340.0, 376.0, 413.0, 455.0, 497.0, 543.0, 590.0,
    641.0, 695.0, 752.0, 812.0, 874.0, 950.0, 1033.0, 1123.0, 1220.0, 1326.0, 1442.0, 1568.0,
    1705.0, 1854.0, 2015.0, 2192.0, 2384.0, 2564.0, 2757.0, 2966.0, 3188.0, 3426.0, 3681.0,
    3955.0, 4247.0, 4560.0, 4895.0, 5254.0, 5638.0, 6049.0, 6489.0, 6959.0, 7462.0, 8001.0,
    8576.0, 9193.0, 9649.0, 10228.0, 10841.0, 11492.0, 12181.0, 18272.0, 19369.0, 20531.0,
    21763.0, 23068.0, 34602.0, 36679.0, 38879.0, 41212.0, 43685.0, 65527.0, 68415.0, 71303.0,
    74191.0, 77079.0, 79967.0, 82855.0, 85743.0, 88631.0, 91519.0, 94407.0, 97295.0, 100183.0,
    103071.0, 105959.0, 108847.0, 111735.0, 114623.0, 117511.0, 120399.0, 123287.0,
];

const POE1_MONSTER_ACCURACY: [f64; 100] = [
    14.0, 15.0, 15.0, 16.0, 17.0, 18.0, 19.0, 20.0, 21.0, 23.0, 24.0, 25.0, 26.0, 28.0, 29.0,
    31.0, 32.0, 34.0, 35.0, 37.0, 39.0, 41.0, 43.0, 45.0, 47.0, 49.0, 52.0, 54.0, 57.0, 59.0,
    62.0, 65.0, 68.0, 71.0, 74.0, 77.0, 81.0, 84.0, 88.0, 92.0, 96.0, 100.0, 105.0, 109.0, 114.0,
    119.0, 124.0, 129.0, 135.0, 140.0, 146.0, 152.0, 159.0, 165.0, 172.0, 179.0, 187.0, 195.0,
    203.0, 211.0, 220.0, 229.0, 238.0, 247.0, 257.0, 268.0, 279.0, 290.0, 301.0, 314.0, 326.0,
    339.0, 352.0, 366.0, 381.0, 396.0, 412.0, 428.0, 444.0, 462.0, 480.0, 499.0, 518.0, 538.0,
    559.0, 580.0, 603.0, 626.0, 650.0, 675.0, 701.0, 728.0, 755.0, 784.0, 814.0, 845.0, 877.0,
    910.0, 945.0, 980.0,
];

const POE1_MONSTER_EVASION: [f64; 100] = [
    67.0, 86.0, 104.0, 124.0, 144.0, 166.0, 188.0, 211.0, 234.0, 259.0, 285.0, 311.0, 339.0,
    368.0, 397.0, 428.0, 460.0, 493.0, 527.0, 563.0, 600.0, 638.0, 677.0, 718.0, 760.0, 804.0,
    849.0, 896.0, 944.0, 994.0, 1046.0, 1100.0, 1155.0, 1212.0, 1271.0, 1332.0, 1395.0, 1460.0,
    1528.0, 1597.0, 1669.0, 1743.0, 1819.0, 1898.0, 1979.0, 2063.0, 2150.0, 2239.0, 2331.0,
    2426.0, 2524.0, 2626.0, 2730.0, 2837.0, 2948.0, 3063.0, 3180.0, 3302.0, 3427.0, 3556.0,
    3689.0, 3826.0, 3967.0, 4112.0, 4262.0, 4416.0, 4575.0, 4739.0, 4907.0, 5081.0, 5260.0,
    5444.0, 5633.0, 5828.0, 6029.0, 6235.0, 6448.0, 6667.0, 6892.0, 7124.0, 7362.0, 7608.0,
    7860.0, 8120.0, 8388.0, 8663.0, 8946.0, 9237.0, 9536.0, 9844.0, 10160.0, 10486.0, 10821.0,
    11165.0, 11519.0, 11883.0, 12258.0, 12643.0, 13038.0, 13445.0,
];

const POE1_MONSTER_ARMOUR: [f64; 100] = [
    12.0, 15.0, 19.0, 23.0, 27.0, 32.0, 37.0, 43.0, 50.0, 57.0, 65.0, 74.0, 83.0, 94.0, 105.0,
    118.0, 132.0, 147.0, 164.0, 182.0, 202.0, 224.0, 248.0, 275.0, 303.0, 334.0, 368.0, 405.0,
    445.0, 489.0, 537.0, 589.0, 646.0, 707.0, 774.0, 846.0, 925.0, 1010.0, 1103.0, 1204.0,
    1313.0, 1432.0, 1560.0, 1700.0, 1850.0, 2014.0, 2191.0, 2383.0, 2591.0, 2815.0, 3059.0,
    3322.0, 3607.0, 3915.0, 4248.0, 4608.0, 4997.0, 5418.0, 5873.0, 6365.0, 6896.0, 7469.0,
    8089.0, 8757.0, 9480.0, 10259.0, 11101.0, 12009.0, 12989.0, 14047.0, 15188.0, 16419.0,
    17747.0, 19178.0, 20722.0, 22387.0, 24182.0, 26117.0, 28203.0, 30451.0, 32873.0, 35483.0,
    38296.0, 41326.0, 44591.0, 48107.0, 51894.0, 55973.0, 60365.0, 65095.0, 70188.0, 75670.0,
    81573.0, 87926.0, 94765.0, 102125.0, 110047.0, 118571.0, 127744.0, 137613.0,
];

const POE1_MONSTER_LIFE: [f64; 100] = [
    22.0, 26.0, 31.0, 36.0, 42.0, 48.0, 55.0, 62.0, 70.0, 78.0, 87.0, 97.0, 107.0, 119.0, 131.0,
    144.0, 158.0, 173.0, 190.0, 207.0, 226.0, 246.0, 267.0, 290.0, 315.0, 341.0, 370.0, 400.0,
    432.0, 467.0, 504.0, 543.0, 585.0, 630.0, 678.0, 730.0, 785.0, 843.0, 905.0, 972.0, 1042.0,
    1118.0, 1198.0, 1284.0, 1375.0, 1472.0, 1575.0, 1685.0, 1802.0, 1927.0, 2059.0, 2200.0,
    2350.0, 2509.0, 2678.0, 2858.0, 3050.0, 3253.0, 3469.0, 3698.0, 3942.0, 4201.0, 4476.0,
    4768.0, 5078.0, 5407.0, 5756.0, 6127.0, 6520.0, 6937.0, 7380.0, 7850.0, 8348.0, 8876.0,
    9436.0, 10030.0, 10660.0, 11328.0, 12036.0, 12787.0, 13582.0, 14425.0, 15319.0, 16265.0,
    17268.0, 18331.0, 19457.0, 20649.0, 21913.0, 23250.0, 24667.0, 26168.0, 27756.0, 29438.0,
    31220.0, 33105.0, 35101.0, 37214.0, 39450.0, 41817.0,
];

const POE2_MONSTER_LIFE: [f64; 100] = [
    15.0, 20.0, 24.0, 28.0, 33.0, 38.0, 45.0, 50.0, 58.0, 67.0, 78.0, 89.0, 103.0, 118.0, 134.0,
    158.0, 178.0, 200.0, 224.0, 249.0, 276.0, 305.0, 335.0, 366.0, 400.0, 434.0, 472.0, 510.0,
    551.0, 593.0, 637.0, 683.0, 731.0, 790.0, 853.0, 921.0, 995.0, 1074.0, 1160.0, 1253.0,
    1353.0, 1462.0, 1578.0, 1705.0, 1841.0, 1967.0, 2101.0, 2244.0, 2395.0, 2556.0, 2726.0,
    2909.0, 3102.0, 3307.0, 3525.0, 3756.0, 4002.0, 4264.0, 4540.0, 4834.0, 5147.0, 5478.0,
    5829.0, 6203.0, 6555.0, 7079.0, 7646.0, 8257.0, 8918.0, 11148.0, 11984.0, 12882.0, 13849.0,
    14887.0, 18609.0, 20005.0, 21505.0, 23118.0, 24852.0, 31065.0, 31997.0, 32956.0, 33945.0,
    34963.0, 36012.0, 37093.0, 38206.0, 39352.0, 40532.0, 41748.0, 43001.0, 44291.0, 45619.0,
    46988.0, 48398.0, 49850.0, 51345.0, 52885.0, 54472.0, 56106.0,
];

const POE1_MONSTER_DAMAGE: [f64; 100] = [
    4.99, 5.56, 6.16, 6.81, 7.5, 8.23, 9.0, 9.82, 10.7, 11.62, 12.6, 13.64, 14.74, 15.91, 17.14,
    18.45, 19.83, 21.29, 22.84, 24.47, 26.19, 28.01, 29.94, 31.96, 34.11, 36.36, 38.75, 41.26,
    43.91, 46.7, 49.65, 52.75, 56.01, 59.45, 63.08, 66.89, 70.91, 75.13, 79.58, 84.26, 89.18,
    94.35, 99.8, 105.52, 111.53, 117.86, 124.5, 131.49, 138.83, 146.53, 154.63, 163.14, 172.07,
    181.45, 191.3, 201.63, 212.48, 223.87, 235.83, 248.37, 261.53, 275.33, 289.82, 305.01,
    320.94, 337.65, 355.18, 373.55, 392.81, 413.01, 434.18, 456.37, 479.62, 504.0, 529.54,
    556.3, 584.35, 613.73, 644.5, 676.75, 710.52, 745.89, 782.94, 821.73, 862.36, 904.9, 949.44,
    996.07, 1044.89, 1096.0, 1149.5, 1205.5, 1264.11, 1325.45, 1389.64, 1456.82, 1527.12,
    1600.68, 1677.64, 1758.17,
];

const POE2_MONSTER_ACCURACY: [f64; 100] = [
    32.0, 35.0, 39.0, 43.0, 48.0, 52.0, 57.0, 62.0, 67.0, 72.0, 78.0, 84.0, 90.0, 96.0, 103.0,
    110.0, 117.0, 124.0, 132.0, 140.0, 149.0, 158.0, 167.0, 176.0, 186.0, 196.0, 207.0, 218.0,
    230.0, 242.0, 254.0, 267.0, 281.0, 295.0, 309.0, 325.0, 340.0, 356.0, 373.0, 391.0, 409.0,
    428.0, 447.0, 468.0, 489.0, 511.0, 533.0, 557.0, 581.0, 606.0, 632.0, 659.0, 688.0, 717.0,
    747.0, 778.0, 810.0, 844.0, 878.0, 914.0, 951.0, 990.0, 1030.0, 1071.0, 1114.0, 1158.0,
    1204.0, 1251.0, 1300.0, 1351.0, 1403.0, 1457.0, 1514.0, 1572.0, 1632.0, 1694.0, 1758.0,
    1824.0, 1893.0, 1964.0, 2038.0, 2114.0, 2192.0, 2273.0, 2357.0, 2444.0, 2534.0, 2626.0,
    2722.0, 2821.0, 2923.0, 3029.0, 3138.0, 3251.0, 3368.0, 3488.0, 3613.0, 3741.0, 3874.0,
    4011.0,
];

const POE2_MONSTER_EVASION: [f64; 100] = [
    24.0, 30.0, 36.0, 43.0, 49.0, 56.0, 63.0, 70.0, 77.0, 84.0, 91.0, 98.0, 105.0, 113.0, 120.0,
    128.0, 136.0, 144.0, 152.0, 160.0, 168.0, 176.0, 185.0, 193.0, 202.0, 211.0, 220.0, 229.0,
    238.0, 247.0, 257.0, 266.0, 276.0, 286.0, 296.0, 306.0, 316.0, 326.0, 337.0, 347.0, 358.0,
    369.0, 380.0, 391.0, 403.0, 414.0, 426.0, 438.0, 449.0, 462.0, 474.0, 486.0, 499.0, 511.0,
    524.0, 537.0, 551.0, 564.0, 578.0, 591.0, 605.0, 619.0, 634.0, 648.0, 663.0, 677.0, 692.0,
    708.0, 723.0, 738.0, 754.0, 770.0, 786.0, 803.0, 819.0, 836.0, 853.0, 870.0, 887.0, 905.0,
    923.0, 941.0, 959.0, 977.0, 996.0, 1015.0, 1034.0, 1053.0, 1073.0, 1093.0, 1113.0, 1133.0,
    1154.0, 1174.0, 1195.0, 1217.0, 1238.0, 1260.0, 1282.0, 1304.0,
];

const POE2_MONSTER_ARMOUR: [f64; 100] = [
    3.0, 6.0, 8.0, 10.0, 13.0, 16.0, 19.0, 22.0, 26.0, 30.0, 34.0, 39.0, 43.0, 49.0, 54.0, 60.0,
    67.0, 73.0, 81.0, 89.0, 97.0, 106.0, 116.0, 126.0, 137.0, 149.0, 161.0, 174.0, 189.0, 204.0,
    220.0, 237.0, 255.0, 274.0, 295.0, 317.0, 340.0, 364.0, 391.0, 418.0, 448.0, 479.0, 512.0,
    547.0, 585.0, 624.0, 666.0, 711.0, 758.0, 808.0, 861.0, 917.0, 976.0, 1039.0, 1105.0, 1176.0,
    1250.0, 1329.0, 1412.0, 1500.0, 1594.0, 1692.0, 1796.0, 1906.0, 2023.0, 2146.0, 2276.0,
    2413.0, 2558.0, 2712.0, 2874.0, 3044.0, 3225.0, 3416.0, 3617.0, 3829.0, 4053.0, 4290.0,
    4540.0, 4803.0, 5081.0, 5375.0, 5684.0, 6011.0, 6355.0, 6718.0, 7101.0, 7505.0, 7930.0,
    8379.0, 8852.0, 9351.0, 9877.0, 10431.0, 11015.0, 11630.0, 12279.0, 12962.0, 13682.0, 14441.0,
];

const POE2_MONSTER_DAMAGE: [f64; 100] = [
    9.16, 10.26, 11.39, 12.57, 13.78, 15.03, 16.32, 17.65, 19.02, 20.44, 21.9, 23.41, 24.97,
    26.57, 28.23, 29.93, 31.69, 33.5, 35.37, 37.29, 39.27, 41.31, 43.41, 45.57, 47.8, 50.09,
    52.45, 54.88, 57.37, 59.94, 62.59, 65.31, 68.1, 70.98, 73.94, 76.98, 80.11, 83.32, 86.63,
    90.02, 93.51, 97.1, 100.79, 104.57, 108.46, 112.46, 116.57, 120.78, 125.12, 129.56, 134.13,
    138.82, 143.64, 148.58, 153.66, 158.87, 164.21, 169.7, 175.34, 181.12, 187.05, 193.14,
    199.38, 205.79, 212.36, 219.11, 226.03, 233.12, 240.4, 247.86, 255.52, 263.37, 271.42,
    279.68, 288.14, 296.82, 305.72, 314.84, 324.19, 333.78, 343.6, 353.67, 364.0, 374.58,
    385.42, 396.53, 407.92, 419.58, 431.54, 443.79, 456.34, 469.2, 482.38, 495.87, 509.7,
    523.86, 538.37, 553.23, 568.46, 584.05,
];

impl GameRules {
    pub const fn for_game(game: Game) -> Self {
        match game {
            Game::Poe1 => Self {
                game,
                life_per_level: 12.0,
                life_base: 38.0,
                mana_per_level: 6.0,
                mana_base: 34.0,
                spirit_base: 0.0,
                base_evasion: 15.0,
                acc_per_level: 2.0,
                life_per_str: 0.5,
                melee_phys_inc_per_str: 0.2,
                acc_per_dex: 2.0,
                evasion_inc_per_dex: 0.2,
                mana_per_int: 0.5,
                es_inc_per_int: 0.1,
                base_crit_multiplier_pct: 150.0,
                crit_ailment_dot_multi: 0.5,
                armour_hit_factor: 5.0,
                default_resist_cap: 75.0,
                hard_resist_cap: 90.0,
                default_resist_penalty: -60.0,
                default_chaos_resist_penalty: -60.0,
                default_suppression_effect: 40.0,
                default_deflect_effect: 0.0,
                deflect_chance_cap: 0.0,
            },
            Game::Poe2 => Self {
                game,
                life_per_level: 12.0,
                life_base: 16.0,
                mana_per_level: 4.0,
                mana_base: 30.0,
                spirit_base: 0.0,
                base_evasion: 7.0,
                acc_per_level: 6.0,
                life_per_str: 2.0,
                melee_phys_inc_per_str: 0.0,
                acc_per_dex: 6.0,
                evasion_inc_per_dex: 0.0,
                mana_per_int: 2.0,
                es_inc_per_int: 0.0,
                base_crit_multiplier_pct: 200.0,
                crit_ailment_dot_multi: 0.0,
                armour_hit_factor: 10.0,
                default_resist_cap: 75.0,
                hard_resist_cap: 90.0,
                default_resist_penalty: -60.0,
                default_chaos_resist_penalty: 0.0,
                default_suppression_effect: 50.0,
                default_deflect_effect: 40.0,
                deflect_chance_cap: 95.0,
            },
        }
    }

    pub fn monster_accuracy(&self, level: u32) -> f64 {
        let idx = (level.clamp(1, 100) - 1) as usize;
        match self.game {
            Game::Poe1 => POE1_MONSTER_ACCURACY[idx],
            Game::Poe2 => POE2_MONSTER_ACCURACY[idx],
        }
    }

    pub fn monster_evasion(&self, level: u32) -> f64 {
        let idx = (level.clamp(1, 100) - 1) as usize;
        match self.game {
            Game::Poe1 => POE1_MONSTER_EVASION[idx],
            Game::Poe2 => POE2_MONSTER_EVASION[idx],
        }
    }

    pub fn monster_armour(&self, level: u32) -> f64 {
        let idx = (level.clamp(1, 100) - 1) as usize;
        match self.game {
            Game::Poe1 => POE1_MONSTER_ARMOUR[idx],
            Game::Poe2 => POE2_MONSTER_ARMOUR[idx],
        }
    }

    pub fn hollow_palm_damage(&self, gem_level: u32) -> (f64, f64) {
        HOLLOW_PALM_DAMAGE[(gem_level.clamp(1, 40) - 1) as usize]
    }

    pub fn ailment_threshold(&self, level: u32) -> f64 {
        POE2_AILMENT_THRESHOLD[(level.clamp(1, 100) - 1) as usize]
    }

    /// PoE1 reads the threshold of an enemy off its life.
    pub fn status_threshold(&self, level: u32, is_boss: bool) -> f64 {
        if self.game == Game::Poe2 {
            return self.ailment_threshold(level);
        }
        let own = POE1_AILMENT_THRESHOLD[(level.clamp(1, 100) - 1) as usize] * if is_boss { 7.68 } else { 1.0 };
        let Some(at) = level.checked_sub(66) else { return own };
        let [life, boss_life, boss_ailment] = POE1_MAP_THRESHOLD[(at as usize).min(POE1_MAP_THRESHOLD.len() - 1)];
        own * if is_boss { boss_life * boss_ailment } else { life }
    }

    /// In percent.
    pub fn leech_resistance(&self, level: u32) -> f64 {
        POE2_LEECH_RESISTANCE[(level.clamp(1, 100) - 1) as usize] / 100.0
    }

    pub fn poise_threshold(&self, level: u32) -> f64 {
        POE2_POISE_THRESHOLD[(level.clamp(1, 100) - 1) as usize]
    }

    pub fn monster_life(&self, level: u32) -> f64 {
        let idx = (level.clamp(1, 100) - 1) as usize;
        match self.game {
            Game::Poe1 => POE1_MONSTER_LIFE[idx],
            Game::Poe2 => POE2_MONSTER_LIFE[idx],
        }
    }

    pub fn monster_damage(&self, level: u32) -> f64 {
        let idx = (level.clamp(1, 100) - 1) as usize;
        match self.game {
            Game::Poe1 => POE1_MONSTER_DAMAGE[idx],
            Game::Poe2 => POE2_MONSTER_DAMAGE[idx],
        }
    }

    #[inline]
    pub fn armour_mitigation(&self, armour: f64, hit_damage: f64) -> f64 {
        if armour == 0.0 || hit_damage <= 0.0 {
            return 0.0;
        }
        armour / (armour.abs() + self.armour_hit_factor * hit_damage)
    }

    #[inline]
    pub fn evade_chance(&self, evasion: f64, enemy_accuracy: f64) -> f64 {
        if evasion <= 0.0 || enemy_accuracy <= 0.0 {
            return 0.0;
        }
        match self.game {
            Game::Poe1 => {
                let raw_hit = (enemy_accuracy / (enemy_accuracy + (evasion / 5.0).powf(0.9)) * 125.0)
                    .round()
                    .clamp(5.0, 100.0);
                ((100.0 - raw_hit) / 100.0).clamp(0.0, 0.95)
            }
            Game::Poe2 => {
                let raw_hit = ((1.0 - (0.95 * evasion) / (evasion + 4.0 * enemy_accuracy)) * 100.0)
                    .round()
                    .clamp(5.0, 100.0);
                ((100.0 - raw_hit) / 100.0).clamp(0.0, 0.95)
            }
        }
    }

    #[inline]
    pub fn deflect_chance(&self, deflection: f64, enemy_accuracy: f64) -> f64 {
        if self.game != Game::Poe2 || deflection < 1.0 || enemy_accuracy <= 0.0 {
            return 0.0;
        }
        let not_deflect = (enemy_accuracy / (enemy_accuracy + deflection * 0.12) * 150.0 - 50.0).round();
        (100.0 - not_deflect).clamp(0.0, self.deflect_chance_cap)
    }

    #[inline]
    pub fn hit_chance(&self, accuracy: f64, enemy_evasion: f64) -> f64 {
        if accuracy <= 0.0 {
            return 0.05;
        }
        if enemy_evasion <= 0.0 {
            return 1.0;
        }
        match self.game {
            Game::Poe1 => {
                let raw = (accuracy / (accuracy + (enemy_evasion / 5.0).powf(0.9)) * 125.0)
                    .round()
                    .clamp(5.0, 100.0);
                raw / 100.0
            }
            Game::Poe2 => {
                let raw = ((accuracy * 1.25) / (accuracy + enemy_evasion * 0.3) * 100.0)
                    .round()
                    .clamp(5.0, 100.0);
                raw / 100.0
            }
        }
    }

    #[inline]
    pub fn hit_chance_uncapped(&self, accuracy: f64, enemy_evasion: f64) -> f64 {
        if accuracy <= 0.0 {
            return 5.0;
        }
        if enemy_evasion <= 0.0 {
            return 100.0;
        }
        match self.game {
            Game::Poe1 => (accuracy / (accuracy + (enemy_evasion / 5.0).powf(0.9)) * 125.0)
                .round()
                .max(5.0),
            Game::Poe2 => ((accuracy * 1.25) / (accuracy + enemy_evasion * 0.3) * 100.0)
                .round()
                .max(5.0),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum PantheonGate {
    Always,
    When { cond: &'static str, neg: bool },
    Per { count: &'static str, limit: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct PantheonBonus {
    pub god: &'static str,
    pub stat: &'static str,
    pub ty: ModType,
    pub value: f64,
    pub gate: PantheonGate,
    pub flags: ModFlags,
}

pub struct ShrineBuff {
    pub option: &'static str,
    pub mods: &'static [(&'static str, ModType, f64)],
}

pub const MAX_CRITICAL_WEAKNESS: f64 = 10.0;

pub const SHRINE_BUFFS: &[ShrineBuff] = &[
    ShrineBuff {
        option: "buffMassiveShrine",
        mods: &[("Life", ModType::Inc, 40.0), ("AreaOfEffect", ModType::Inc, 40.0)],
    },
    ShrineBuff {
        option: "buffLesserMassiveShrine",
        mods: &[("Life", ModType::Inc, 20.0), ("AreaOfEffect", ModType::Inc, 20.0)],
    },
    ShrineBuff { option: "buffImpenetrableShrine", mods: &[("Armour", ModType::Inc, 100.0), ("Evasion", ModType::Inc, 100.0), ("EnergyShield", ModType::Inc, 100.0)] },
    ShrineBuff { option: "buffLesserImpenetrableShrine", mods: &[("Armour", ModType::Inc, 50.0), ("Evasion", ModType::Inc, 50.0), ("EnergyShield", ModType::Inc, 50.0)] },
    ShrineBuff { option: "buffBrutalShrine", mods: &[("Damage", ModType::Inc, 50.0)] },
    ShrineBuff { option: "buffLesserBrutalShrine", mods: &[("Damage", ModType::Inc, 20.0)] },
    ShrineBuff {
        option: "buffResistanceShrine",
        mods: &[
            ("ElementalResist", ModType::Base, 50.0),
            ("ElementalResistMax", ModType::Base, 10.0),
            ("ChaosResistMax", ModType::Base, 10.0),
        ],
    },
    ShrineBuff {
        option: "buffLesserResistanceShrine",
        mods: &[
            ("ElementalResist", ModType::Base, 25.0),
            ("ElementalResistMax", ModType::Base, 2.0),
            ("ChaosResistMax", ModType::Base, 2.0),
        ],
    },
    ShrineBuff {
        option: "buffResonatingShrine",
        mods: &[
            ("PowerChargesMax", ModType::Base, 1.0),
            ("FrenzyChargesMax", ModType::Base, 1.0),
            ("EnduranceChargesMax", ModType::Base, 1.0),
        ],
    },
    ShrineBuff { option: "buffDiamondShrine", mods: &[("CritChance", ModType::Override, 100.0)] },
    ShrineBuff {
        option: "buffAccelerationShrine",
        mods: &[("ActionSpeed", ModType::Inc, 50.0), ("ProjectileSpeed", ModType::Inc, 80.0)],
    },
    ShrineBuff {
        option: "buffLesserAccelerationShrine",
        mods: &[("ActionSpeed", ModType::Inc, 10.0), ("ProjectileSpeed", ModType::Inc, 30.0)],
    },
    ShrineBuff { option: "buffDivineShrine", mods: &[("DamageTaken", ModType::More, -100.0)] },
    ShrineBuff { option: "buffEchoingShrine", mods: &[("Speed", ModType::More, 100.0), ("RepeatCount", ModType::Base, 1.0)] },
    ShrineBuff {
        option: "buffReplenishingShrine",
        mods: &[("ManaRegen", ModType::Inc, 200.0), ("LifeRegenPercent", ModType::Base, 6.7)],
    },
    ShrineBuff {
        option: "buffLesserReplenishingShrine",
        mods: &[("ManaRegen", ModType::Inc, 100.0), ("LifeRegenPercent", ModType::Base, 3.3)],
    },
    ShrineBuff { option: "buffBloodShrineOfRats", mods: &[("ElementalDamageGainAsChaos", ModType::Base, 30.0)] },
    ShrineBuff { option: "buffBloodShrineOfLocusts", mods: &[("DotMultiplier", ModType::Base, 30.0)] },
    ShrineBuff {
        option: "buffBloodShrineOfCrows",
        mods: &[
            ("ChaosResist", ModType::Base, 50.0),
            ("ElementalDamageFromHitsTakenAsChaos", ModType::Base, 10.0),
            ("PhysicalDamageFromHitsTakenAsChaos", ModType::Base, 10.0),
        ],
    },
    ShrineBuff { option: "buffGloomShrine", mods: &[("NonChaosDamageGainAsChaos", ModType::Base, 10.0)] },
    ShrineBuff { option: "buffGreaterFreezingShrine", mods: &[("PhysicalDamageGainAsCold", ModType::Base, 30.0)] },
    ShrineBuff { option: "buffGreaterShockingShrine", mods: &[("PhysicalDamageGainAsLightning", ModType::Base, 30.0)] },
    ShrineBuff { option: "buffGreaterSkeletalShrine", mods: &[("PhysicalDamageGainAsChaos", ModType::Base, 30.0)] },
];

pub const POE2_SHRINE_BUFFS: &[ShrineBuff] = &[
    ShrineBuff {
        option: "Acceleration",
        mods: &[("Speed", ModType::Inc, 60.0), ("WarcrySpeed", ModType::Inc, 60.0), ("MovementSpeed", ModType::Inc, 40.0)],
    },
    ShrineBuff { option: "Diamond", mods: &[("CritChance", ModType::Override, 100.0)] },
    ShrineBuff {
        option: "Enduring",
        mods: &[
            ("Armour", ModType::Inc, 100.0),
            ("Evasion", ModType::Inc, 100.0),
            ("EnergyShield", ModType::Inc, 100.0),
            ("Ward", ModType::Inc, 100.0),
            ("Life", ModType::Inc, 50.0),
        ],
    },
    ShrineBuff { option: "Gloom", mods: &[("DamageGainAsChaos", ModType::Base, 25.0)] },
    ShrineBuff { option: "Replenishing", mods: &[("LifeRegenPercent", ModType::Base, 10.0)] },
    ShrineBuff {
        option: "Resistance",
        mods: &[
            ("ElementalResist", ModType::Base, 50.0),
            ("ElementalResistMax", ModType::Base, 10.0),
            ("ChaosResistMax", ModType::Base, 10.0),
        ],
    },
    ShrineBuff { option: "Freezing", mods: &[("DamageGainAsCold", ModType::Base, 50.0)] },
    ShrineBuff { option: "Meteoric", mods: &[("DamageGainAsFire", ModType::Base, 50.0)] },
    ShrineBuff { option: "Tempest", mods: &[("DamageGainAsLightning", ModType::Base, 50.0)] },
];

const fn pantheon(
    god: &'static str,
    stat: &'static str,
    ty: ModType,
    value: f64,
    gate: PantheonGate,
) -> PantheonBonus {
    PantheonBonus { god, stat, ty, value, gate, flags: ModFlags::empty() }
}

const fn when(cond: &'static str, neg: bool) -> PantheonGate {
    PantheonGate::When { cond, neg }
}

const fn per(count: &'static str, limit: f64) -> PantheonGate {
    PantheonGate::Per { count, limit }
}

pub const PANTHEON_BONUSES: &[PantheonBonus] = &[
    PantheonBonus { flags: ModFlags::DOT, ..pantheon("Arakaali", "ChaosResist", ModType::Base, 40.0, PantheonGate::Always) },
    pantheon("Lunaris", "MovementSpeed", ModType::Inc, 1.0, per("NearbyEnemies", 8.0)),
    pantheon("Lunaris", "PhysicalDamageReduction", ModType::Base, 1.0, per("NearbyEnemies", 8.0)),
    pantheon("Lunaris", "AvoidProjectilesChance", ModType::Base, 10.0, PantheonGate::Always),
    pantheon("Lunaris", "ElementalDamageTaken", ModType::Inc, -6.0, when("BeenHitRecently", false)),
    pantheon("Solaris", "PhysicalDamageReduction", ModType::Base, 6.0, when("OnlyOneNearbyEnemy", false)),
    pantheon("Solaris", "ElementalDamageTaken", ModType::Inc, -8.0, when("BeenHitRecently", true)),
    pantheon("TheBrineKing", "SelfChillEffect", ModType::Inc, -50.0, PantheonGate::Always),
    pantheon("TheBrineKing", "StunRecovery", ModType::Inc, 30.0, PantheonGate::Always),
    pantheon("TheBrineKing", "AvoidFreeze", ModType::Base, 100.0, PantheonGate::Always),
    pantheon("Arakaali", "SelfDebuffExpirationRate", ModType::Base, 20.0, PantheonGate::Always),
    pantheon("Arakaali", "DamageTakenOverTime", ModType::Inc, -10.0, PantheonGate::Always),
    pantheon("Yugul", "CurseEffectOnSelf", ModType::Inc, -30.0, PantheonGate::Always),
    pantheon("Garukhan", "SelfShockEffect", ModType::Inc, -60.0, PantheonGate::Always),
    pantheon("Garukhan", "BlindImmune", ModType::Flag, 1.0, PantheonGate::Always),
    pantheon("Shakari", "SelfPoisonDuration", ModType::More, -50.0, PantheonGate::Always),
    pantheon("Abberath", "SelfIgniteDuration", ModType::More, -60.0, PantheonGate::Always),
    pantheon("Ryslatha", "LifeFlaskChargesGenerated", ModType::Base, 1.0, when("UsingLifeFlask", true)),
    pantheon("Ralakesh", "PhysicalDamageTakenOverTime", ModType::Inc, -25.0, when("Moving", false)),
    pantheon("Shakari", "ChaosDamageTaken", ModType::Inc, -5.0, PantheonGate::Always),
    pantheon("Gruthkul", "PhysicalDamageReduction", ModType::Base, 1.0, per("BeenHitRecently", 5.0)),
    pantheon("Tukohama", "PhysicalDamageReduction", ModType::Base, 3.0, per("StationarySeconds", 3.0)),
    pantheon("Tukohama", "LifeRegenPercent", ModType::Base, 2.0, when("Stationary", false)),
    pantheon("Abberath", "MovementSpeed", ModType::Inc, 10.0, when("OnBurningGround", false)),
    pantheon("Ryslatha", "FlaskLifeRecovery", ModType::Inc, 60.0, when("LowLife", false)),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClusterSize {
    Small,
    Medium,
    Large,
}

impl ClusterSize {
    pub fn of_base(base_name: &str) -> Self {
        if base_name.contains("Large") {
            Self::Large
        } else if base_name.contains("Medium") {
            Self::Medium
        } else {
            Self::Small
        }
    }

    pub fn index(self) -> u32 {
        self as u32
    }

    fn max_nodes(self) -> usize {
        match self {
            Self::Small => 3,
            Self::Medium => 6,
            Self::Large => 12,
        }
    }

    pub fn clamp_nodes(self, count: usize) -> usize {
        let min = match self {
            Self::Small => 2,
            Self::Medium => 4,
            Self::Large => 8,
        };
        count.clamp(min, self.max_nodes())
    }

    pub fn socket_slots(self, sockets: usize) -> Vec<(u32, u8)> {
        let slots: &[u8] = if sockets == 1 && self == Self::Large { &[1] } else { &[0, 2, 1] };
        self.socket_positions(sockets).into_iter().zip(slots.iter().copied()).collect()
    }

    fn socket_positions(self, sockets: usize) -> Vec<u32> {
        let all: &[u32] = match self {
            Self::Small => &[4],
            Self::Medium => &[6],
            Self::Large if sockets == 1 => &[6],
            Self::Large => &[4, 8, 6],
        };
        all.iter().copied().take(sockets).collect()
    }

    pub fn notable_positions(self, nodes: usize, sockets: usize, notables: usize) -> Vec<u32> {
        let taken = self.socket_positions(sockets);
        let all: &[u32] = match self {
            Self::Small => &[4],
            Self::Medium => &[6, 10, 2, 0],
            Self::Large => &[6, 4, 8, 10, 2],
        };
        let mut positions: Vec<u32> = all
            .iter()
            .map(|&p| match (self, p) {
                (Self::Medium, 6) if sockets == 0 && notables == 2 => 4,
                (Self::Medium, 10) if sockets == 0 && notables == 2 => 8,
                (Self::Medium, _) if sockets == 0 && notables == 2 => p,
                (Self::Medium, 10) if nodes == 4 => 9,
                (Self::Medium, 2) if nodes == 4 => 3,
                _ => p,
            })
            .filter(|p| !taken.contains(p))
            .take(notables)
            .collect();
        positions.sort_unstable();
        positions
    }

    pub fn small_positions(self, nodes: usize, sockets: usize, notables: &[u32]) -> Vec<u32> {
        let taken = self.socket_positions(sockets);
        let all: &[u32] = match self {
            Self::Small => &[0, 4, 2],
            Self::Medium => &[0, 6, 8, 4, 10, 2],
            Self::Large => &[0, 4, 6, 8, 10, 2, 7, 5, 9, 3, 11, 1],
        };
        all.iter()
            .map(|&p| match (self, nodes, p) {
                (Self::Medium, 5, 4) | (Self::Medium, 4, 4) => 3,
                (Self::Medium, 4, 8) => 9,
                _ => p,
            })
            .filter(|p| !taken.contains(p) && !notables.contains(p))
            .take(nodes.saturating_sub(sockets + notables.len()))
            .collect()
    }
}
